import CFlash
import Foundation
import Testing

@testable import FlashCore

struct IntegrationsTests {
    @Test func projectsSupplyAndScopeLeftRoundTrip() throws {
        let dir = FileManager.default.temporaryDirectory.appending(
            path: "flash-core-int1-\(UUID().uuidString)", directoryHint: .isDirectory
        )
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: dir) }

        #expect(Core.Features.integrations.rawValue == UInt64(FLASH_CONFIG_FLAG_INTEGRATIONS))
        let core = try Core(dataDirectory: dir, features: [.integrations]) { _ in }
        try core.projectsSupply(source: .xcode, paths: [])
        try core.projectsSupply(source: .xcode, paths: ["/tmp/Alpha.xcodeproj"])
        try core.scopeLeft(.projects)
        try core.scopeLeft(.obsidian)
        try core.scopeLeft(.root)

        let tooMany = (0..<65).map { "/tmp/p\($0).xcodeproj" }
        #expect(throws: FlashError.self) {
            try core.projectsSupply(source: .xcode, paths: tooMany)
        }
    }
}
