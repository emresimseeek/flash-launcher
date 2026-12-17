import Foundation
import Testing

@testable import FlashCore

@Suite("Flash Sparks (Agents) Core FFI")
struct AgentsTests {
    @Test("agents state and commands round-trip over the C ABI and emit agentsChanged")
    func agentsRoundTrip() async throws {
        let dir = testDataDirectory("agents-ffi")
        let repo = dir.appending(path: "repo")
        try FileManager.default.createDirectory(at: repo, withIntermediateDirectories: true)
        try """
        { "mcpServers": { "stitch": { "url": "https://stitch.example.com/mcp" } } }
        """.write(to: repo.appending(path: ".mcp.json"), atomically: true, encoding: .utf8)

        let log = EventLog()
        let core = try Core(
            dataDirectory: dir.appending(path: "data"),
            decimalSeparator: .dot,
            features: [.agents]
        ) { event in
            log.record(event)
        }

        let initialJSON = try core.agentsStateJSON()
        #expect(initialJSON.contains("\"enabled\":true"))
        #expect(initialJSON.contains("\"presence\""))

        let addCmd = try JSONSerialization.data(withJSONObject: [
            "op": "project_add",
            "root_path": repo.path(percentEncoded: false),
            "worktree_mode": "in_place",
        ])
        let addedRaw = try core.agentsCommandJSON(String(decoding: addCmd, as: UTF8.self))
        let addedObj = try #require(
            JSONSerialization.jsonObject(with: Data(addedRaw.utf8)) as? [String: Any]
        )
        let proj = try #require(addedObj["project"] as? [String: Any])
        let projectId = try #require(proj["id"] as? String)

        let sawChanged = try await log.next(within: 3) { ev -> Bool? in
            if case .agentsChanged = ev { return true }
            return nil
        }
        #expect(sawChanged == true)

        let statusCmd = try JSONSerialization.data(withJSONObject: [
            "op": "project_mcp_status",
            "project_id": projectId,
        ])
        let statusRaw = try core.agentsCommandJSON(String(decoding: statusCmd, as: UTF8.self))
        #expect(statusRaw.contains("\"repo_manifest_trusted\":false"))
        #expect(statusRaw.contains("\"sha256_hex\""))

        let threadCmd = try JSONSerialization.data(withJSONObject: [
            "op": "thread_create",
            "project_id": projectId,
            "interaction_mode": "plan",
            "reasoning_effort": "high",
        ])
        let threadRaw = try core.agentsCommandJSON(String(decoding: threadCmd, as: UTF8.self))
        #expect(threadRaw.contains("\"interaction_mode\":\"plan\""))
        #expect(threadRaw.contains("\"reasoning_effort\":\"high\""))
    }
}
