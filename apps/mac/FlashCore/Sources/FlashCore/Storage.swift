import CFlash

extension Core {
    /// Returns once every pick queued before the call is on disk, waiting at most `timeout`
    /// (1 ms to 60 s; anything else is `.invalidArgument`, expiry is `.timeout`). Queued file
    /// changes and scans are waited for first, so a flush during a long scan can time out.
    public func flush(timeout: Duration) throws(FlashError) {
        let (seconds, attoseconds) = timeout.components
        // Out-of-range values are passed as 0, which the core refuses with .invalidArgument; the
        // overflow check comes first because a trapping multiply would end the process instead.
        let (scaled, mulOverflow) = seconds.multipliedReportingOverflow(by: 1000)
        let (ms, addOverflow) = scaled.addingReportingOverflow(
            attoseconds / 1_000_000_000_000_000)
        let fits = !mulOverflow && !addOverflow && ms >= 0 && ms <= Int64(UInt32.max)
        let clamped = fits ? UInt32(ms) : 0
        try check { flash_core_flush(handle, clamped, $0) }
    }

    /// Deletes every learned ranking row (picks and frecency) and the list of recent searches;
    /// clipboard history, quicklinks and settings stay. Returns once the delete is on disk; on
    /// failure nothing changed.
    public func clearLearnedHistory() throws(FlashError) {
        try check { flash_ranking_clear(handle, $0) }
    }

    /// Recent root search queries that ended in an activation, newest first (at most 20). RAM only.
    public func queryHistory() throws(FlashError) -> [String] {
        var block: UnsafeMutablePointer<FlashListHeader>?
        try check { flash_query_history(handle, &block, $0) }
        return try ListBlock.read(
            block,
            kind: FLASH_LIST_KIND_QUERY_HISTORY.rawValue,
            minimumRecordSize: MemoryLayout<FlashQueryRecord>.size
        ) { (list) throws(FlashError) in
            var out: [String] = []
            for index in 0..<list.count {
                let raw = list.record(index, as: FlashQueryRecord.self)
                out.append(try list.text(raw.text))
            }
            return out
        }
    }

    /// Drops the learned frecency stamp and every query pick of `itemKey` in RAM immediately and
    /// queues the disk deletes on the writer thread.
    public func forgetRanking(_ itemKey: String) throws(FlashError) {
        var key = itemKey
        try key.withTypedUTF8 { (bytes) throws(FlashError) in
            try check { flash_ranking_forget(handle, bytes.baseAddress, bytes.count, $0) }
        }
    }

    /// Unstable test hook: fixes the core clock at `unixMs`, or returns to the system clock for 0.
    func testSetClock(unixMs: Int64) throws(FlashError) {
        try check { flash_test_set_clock(handle, unixMs, $0) }
    }

    /// Unstable test/timing-mode hook: overrides the home directory that Projects and Obsidian
    /// readers treat as `<home>`.
    public func testSetIntegrationHome(_ home: String) throws(FlashError) {
        var home = home
        try home.withTypedUTF8 { (bytes) throws(FlashError) in
            let str = FlashStr(ptr: bytes.baseAddress, len: bytes.count)
            try check { flash_test_set_integration_home(handle, str, $0) }
        }
    }
}
