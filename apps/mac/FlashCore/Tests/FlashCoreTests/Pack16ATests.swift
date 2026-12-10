import CFlash
import Foundation
import Testing

@testable import FlashCore

@Suite struct Pack16ATests {
    @Test func constantsMatchHeader() {
        #expect(Core.Features.pack16A.rawValue == 0)
        #expect(Core.Features.pack16A.flags2 == UInt64(FLASH_CONFIG_FLAG2_PACK16_A))
        #expect(Core.Features.pack16A.flags2 == 64)
        #expect(SearchScope.folderBrowse.rawValue == FLASH_SCOPE_FOLDER_BROWSE.rawValue)
        #expect(SearchScope.folderBrowse.rawValue == 51)
        #expect(SearchScope.largeFiles.rawValue == FLASH_SCOPE_LARGE_FILES.rawValue)
        #expect(SearchScope.largeFiles.rawValue == 52)
        #expect(SearchScope.gitRepos.rawValue == FLASH_SCOPE_GIT_REPOS.rawValue)
        #expect(SearchScope.gitRepos.rawValue == 53)
        #expect(SearchScope.sshHosts.rawValue == FLASH_SCOPE_SSH_HOSTS.rawValue)
        #expect(SearchScope.sshHosts.rawValue == 54)
        #expect(SearchScope.devTester.rawValue == FLASH_SCOPE_DEV_TESTER.rawValue)
        #expect(SearchScope.devTester.rawValue == 55)
        #expect(FLASH_RECORD_KIND_GIT_REPO.rawValue == 51)
        #expect(FLASH_RECORD_KIND_SSH_HOST.rawValue == 52)
        #expect(FLASH_RECORD_KIND_DEV_TESTER.rawValue == 53)
        #expect(FLASH_PLUGIN_FOLDER_BROWSE == 63)
        #expect(FLASH_PLUGIN_LARGE_FILES == 64)
        #expect(FLASH_PLUGIN_GIT_REPOS == 65)
        #expect(FLASH_PLUGIN_SSH_HOSTS == 66)
        #expect(FLASH_PLUGIN_DEV_TESTER == 67)
    }

    @Test func devTesterAndFeatureFlagGatingRoundtrip() async throws {
        let dir = testDataDirectory("pack16a-roundtrip")
        let events = EventLog()
        let core = try Core(dataDirectory: dir, features: [.pack16A]) { events.record($0) }

        let qRegex = try core.search(#"/([a-z]+)-(\d+)/gi item-42 foo-99"#, scope: .devTester)
        let bRegex = try await events.block(qRegex)
        try #require(bRegex.count == 3)
        #expect(try bRegex.record(at: 0).title == "2 matches found")
        #expect(try bRegex.record(at: 1).title == "item-42")
        let action = try core.activate(queryNo: qRegex, blockNo: bRegex.blockNo, row: 1, pick: .primary)
        #expect(action == .copyText("item-42"))

        let offDir = testDataDirectory("pack16a-off")
        let offEvents = EventLog()
        let offCore = try Core(dataDirectory: offDir, features: []) { offEvents.record($0) }
        for scope in [
            SearchScope.folderBrowse, .largeFiles, .gitRepos, .sshHosts, .devTester,
        ] {
            do {
                _ = try offCore.search("", scope: scope)
                Issue.record("expected invalidArgument when pack16A feature bit is off for \(scope)")
            } catch {
                #expect(error.kind == .invalidArgument)
            }
        }
    }
}
