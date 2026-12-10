import FlashCore
import Foundation

/// Default stubs on `CoreClient` so lightweight test fakes do not have to implement M6a Rich UI
/// bridge calls unless a test specifically exercises them, plus live `Core` forwarding.
extension CoreClient {
    public func search(
        _ text: String, scope: SearchScope, plugin: String, filter: String, cursor: String
    ) throws(FlashError) -> UInt64 {
        if scope == .plugin {
            return try pluginSearch(text, plugin: plugin)
        }
        return try search(text, scope: scope, plugin: plugin)
    }

    public func blockLayout(queryNo: UInt64, blockNo: UInt64) throws(FlashError) -> (
        BlockLayoutInfo, [LayoutRecord]
    ) {
        (BlockLayoutInfo(), [])
    }

    public func pageActions(plugin: String, pageNo: UInt32) throws(FlashError) -> [RowAction] {
        []
    }

    public func pageActivate(plugin: String, pageNo: UInt32, pick: UInt32) throws(FlashError) -> FlashAction {
        .none
    }

    public func pluginRowDetail(queryNo: UInt64, blockNo: UInt64, row: UInt32) throws(FlashError) -> [DocRun] {
        []
    }

    public func activatePluginAction(
        queryNo: UInt64, blockNo: UInt64, row: UInt32, actionIndex: UInt32
    ) throws(FlashError) -> FlashAction {
        let pick: Pick =
            switch actionIndex {
            case 0: .primary
            case 1: .alternate
            case 2: .action3
            case 3: .action4
            case 4: .action5
            case 5: .action6
            case 6: .action7
            case 7: .action8
            default: .primary
            }
        return try activate(queryNo: queryNo, blockNo: blockNo, row: row, pick: pick)
    }
}

extension Core {
    public func search(
        _ text: String, scope: SearchScope, plugin: String, filter: String, cursor: String
    ) throws(FlashError) -> UInt64 {
        try search(
            text, scope: scope, limit: 0, offset: 0, plugin: plugin, clipKinds: [], tag: "",
            filter: filter, cursor: cursor)
    }
}
