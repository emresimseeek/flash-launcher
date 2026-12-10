import Foundation
import Testing

@testable import FlashCore

/// Every bridge-playable scenario (no fault step), one case each, one after another.
@Suite(.serialized) @MainActor struct ScenarioTests {
    nonisolated static let cases = Scenarios.bridgeCases()

    @Test(arguments: cases)
    func scenario(_ c: ScenarioCase) async throws {
        let s = try Scenarios.scenario(c)
        let player = ScenarioPlayer(s)
        try await player.play()
    }

    /// The cases are exactly the scenarios without a fault step: at least the 161 the name list pins.
    @Test func playsEveryBridgeScenario() throws {
        var count = 0
        for area in Scenarios.areas {
            count += try Scenarios.load(area).scenarios.filter { !$0.rustOnly }.count
        }
        #expect(count == Self.cases.count)
        #expect(count >= 161)
    }

    /// An older query's block queued behind the newer query's first block is caught.
    @Test func anOlderBlockAfterTheNewerFirstBlockIsCaught() {
        func block(_ q: UInt64, _ seq: UInt64) -> Block {
            var b = Block(queryNo: q, blockNo: 1, rows: [])
            b.seq = seq
            return b
        }
        #expect(lateOlderBlock([block(1, 1), block(1, 3)], 2, 2)?.seq == 3)
        #expect(lateOlderBlock([block(1, 1), block(2, 4), block(3, 5)], 2, 2) == nil)
    }

    /// The player wiring: a take and the step after `parallel` both fail on a late older block.
    @Test func thePlayerFailsOnALateOlderBlock() async throws {
        func block(_ q: UInt64, _ seq: UInt64) -> Block {
            var b = Block(queryNo: q, blockNo: 1, rows: [])
            b.seq = seq
            return b
        }
        let c = ScenarioCase(name: "cancellation.superseded_query", file: "cancellation")
        let player = ScenarioPlayer(try Scenarios.scenario(c))
        // Query 2's block arrived first (seq 1), query 1's after it (seq 2).
        player.blocks[0] = [block(2, 1), block(1, 2)]
        await #expect(throws: ScenarioFailure.self) { _ = try await player.takeBlocks(0, 2, 1) }
        player.floor = (0, 5)
        player.blocks[0] = [block(4, 9)]
        #expect(throws: ScenarioFailure.self) { try player.checkExtraBlock() }
    }

    /// The shared negative fixtures fail the load.
    @Test func badFixturesFailTheLoad() throws {
        let dir = Scenarios.directory.appending(path: "fixtures")
        let names = try FileManager.default.contentsOfDirectory(atPath: dir.path).filter { $0.hasPrefix("bad-") }
        #expect(names.count >= 4)
        for name in names {
            let data = try Data(contentsOf: dir.appending(path: name))
            #expect(throws: ScenarioFailure.self, "\(name)") { try Loader.load(data, file: name) }
        }
    }
}
