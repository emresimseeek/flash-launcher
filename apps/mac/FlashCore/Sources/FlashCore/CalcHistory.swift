import CFlash

extension Core {
    /// Removes the calculator history entry named by `itemKey` (`calc_history:history:<hex>`).
    public func deleteCalcHistoryEntry(itemKey: String) throws(FlashError) {
        var key = itemKey
        try key.withTypedUTF8 { (bytes) throws(FlashError) in
            try check { flash_calc_history_delete(handle, bytes.baseAddress, bytes.count, $0) }
        }
    }

    /// Removes every calculator history entry and returns how many rows went.
    @discardableResult
    public func clearCalcHistory() throws(FlashError) -> UInt64 {
        var removed: UInt64 = 0
        try check { flash_calc_history_clear(handle, &removed, $0) }
        return removed
    }
}
