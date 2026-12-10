import CFlash

/// One installed app as the Mac app found it.
public struct AppRecord: Sendable, Equatable {
    public var stableID: String
    public var name: String
    public var altNames: [String]
    public var launch: String
    public var iconKey: String
    public var modifiedMs: Int64
    /// The file "Show in Finder" selects; empty when the app has none, so its list has no reveal
    /// entry and its alternate pick opens it.
    public var revealPath: String

    public init(
        stableID: String, name: String, altNames: [String] = [], launch: String, iconKey: String = "",
        modifiedMs: Int64 = 0, revealPath: String = ""
    ) {
        self.stableID = stableID
        self.name = name
        self.altNames = altNames
        self.launch = launch
        self.iconKey = iconKey
        self.modifiedMs = modifiedMs
        self.revealPath = revealPath
    }
}

extension Core {
    /// Replaces the installed apps; invalid input throws and changes nothing. A repeated stable id
    /// keeps its first record, so pass the preferred copy first.
    public func appsSync(_ apps: [AppRecord]) throws(FlashError) {
        try withNativeApps(apps, removed: []) { (records, count, _, _) throws(FlashError) in
            try check { flash_apps_sync(handle, records, count, MemoryLayout<FlashAppRecordV2>.stride, $0) }
        }
    }

    /// Adds or updates `added` and removes the `removed` stable ids, atomically. A repeated stable
    /// id in `added` keeps its first record.
    public func appsChanged(added: [AppRecord], removed: [String]) throws(FlashError) {
        try withNativeApps(added, removed: removed) { (records, count, gone, goneCount) throws(FlashError) in
            try check {
                flash_apps_changed(
                    handle, records, count, MemoryLayout<FlashAppRecordV2>.stride, gone, goneCount, $0)
            }
        }
    }
}

/// Lends `apps` and `removed` as C arrays for one call. Every string lives in one byte buffer,
/// so the whole call costs a few array allocations instead of one bridge copy per string. The
/// records are `FlashAppRecordV2`s, passed at `MemoryLayout<FlashAppRecordV2>.stride`.
func withNativeApps<R>(
    _ apps: [AppRecord], removed: [String],
    _ body: (UnsafePointer<FlashAppRecord>?, Int, UnsafePointer<FlashStr>?, Int) throws(FlashError) -> R
) throws(FlashError) -> R {
    var packer = TextPacker()
    var altSpans: [TextPacker.Span] = []
    var shapes:
        [(
            id: TextPacker.Span, name: TextPacker.Span, launch: TextPacker.Span, icon: TextPacker.Span,
            alts: TextPacker.Span, modified: Int64, reveal: TextPacker.Span
        )] = []
    for app in apps {
        let altStart = altSpans.count
        for alt in app.altNames {
            altSpans.append(packer.append(alt))
        }
        let alts = TextPacker.Span(start: altStart, count: app.altNames.count)
        let reveal = packer.append(app.revealPath)
        shapes.append(
            (
                packer.append(app.stableID), packer.append(app.name), packer.append(app.launch),
                packer.append(app.iconKey), alts, app.modifiedMs, reveal
            ))
    }
    let removedSpans = removed.map { packer.append($0) }
    return try packer.withBytes { (raw) throws(FlashError) -> R in
        func str(_ span: TextPacker.Span) -> FlashStr { TextPacker.slice(span, in: raw) }
        let alts = altSpans.map(str)
        return try alts.withUnsafeBufferPointer { (altBuffer) throws(FlashError) -> R in
            let records = shapes.map { shape in
                FlashAppRecordV2(
                    v1: FlashAppRecord(
                        stable_id: str(shape.id),
                        name: str(shape.name),
                        alt_names: shape.alts.count == 0 ? nil : altBuffer.baseAddress.map { $0 + shape.alts.start },
                        alt_count: shape.alts.count,
                        launch: str(shape.launch),
                        icon_key: str(shape.icon),
                        modified_ms: shape.modified
                    ),
                    reveal_path: str(shape.reveal)
                )
            }
            let gone = removedSpans.map(str)
            return try records.withUnsafeBufferPointer { (recordBuffer) throws(FlashError) -> R in
                // Each record starts with its `FlashAppRecord`, which is what the C signature names;
                // the core strides by the size passed beside it and Swift never reads through this
                // pointer.
                let first = recordBuffer.baseAddress.map {
                    UnsafeRawPointer($0).assumingMemoryBound(to: FlashAppRecord.self)
                }
                return try gone.withUnsafeBufferPointer { (goneBuffer) throws(FlashError) -> R in
                    try body(first, recordBuffer.count, goneBuffer.baseAddress, goneBuffer.count)
                }
            }
        }
    }
}
