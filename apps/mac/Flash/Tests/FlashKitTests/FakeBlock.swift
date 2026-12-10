import FlashCore
import Foundation

@testable import FlashKit

/// A block with fixed rows.
@MainActor
final class FakeBlock: RowBlock {
    let queryNo: UInt64
    let blockNo: UInt64
    let rows: [ResultRow]
    /// Each row's plugin and slot; empty means unknown, as an older fake block had none.
    let identities: [RowIdentity]

    init(queryNo: UInt64, blockNo: UInt64 = 1, rows: [ResultRow], identities: [RowIdentity] = []) {
        self.queryNo = queryNo
        self.blockNo = blockNo
        self.rows = rows
        self.identities = identities
    }

    func identity(at index: Int) -> RowIdentity? {
        identities.indices.contains(index) ? identities[index] : nil
    }

    convenience init(queryNo: UInt64, blockNo: UInt64 = 1, titles: [String]) {
        self.init(
            queryNo: queryNo, blockNo: blockNo,
            rows: titles.map { ResultRow(title: $0, iconKey: "id.\($0)", kind: ResultRow.appKind) })
    }

    var count: Int { rows.count }

    func row(at index: Int) -> ResultRow? {
        rows.indices.contains(index) ? rows[index] : nil
    }
}
