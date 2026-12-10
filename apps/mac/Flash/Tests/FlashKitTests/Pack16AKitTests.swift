import AppKit
import FlashCore
import Testing

@testable import FlashKit

@Suite struct Pack16AKitTests {
    @Test @MainActor func scopesIconsAndLabelsMatchContract() {
        #expect(LauncherController.searchScope(for: .folderBrowse) == .folderBrowse)
        #expect(LauncherController.searchScope(for: .largeFiles) == .largeFiles)
        #expect(LauncherController.searchScope(for: .gitRepos) == .gitRepos)
        #expect(LauncherController.searchScope(for: .sshHosts) == .sshHosts)
        #expect(LauncherController.searchScope(for: .devTester) == .devTester)

        for key in ["files.browse", "files.large", "dev.git_repos", "dev.ssh", "dev.tester", "dev.regex"] {
            let symbol = CommandSymbols.symbol(forIconKey: key)
            #expect(symbol != CommandSymbols.fallbackSymbol, "\(key) missing symbol")
            #expect(NSImage(systemSymbolName: symbol, accessibilityDescription: nil) != nil, "\(symbol)")
        }
        for rowKey in ["ssh.host", "dev_tester.cron", "dev_tester.regex"] {
            let symbol = CommandSymbols.symbol(forIconKey: rowKey)
            #expect(symbol != CommandSymbols.fallbackSymbol, "\(rowKey) missing row symbol")
            #expect(NSImage(systemSymbolName: symbol, accessibilityDescription: nil) != nil, "\(symbol)")
        }

        let repoRow = ResultRow(
            title: "flash", subtitle: "~/Desktop/flash", iconKey: "/tmp/flash", accessory: "main",
            kind: ResultRow.gitRepoKind)
        let sshRow = ResultRow(
            title: "prod", subtitle: "deploy@api.internal", iconKey: "ssh.host", accessory: "SSH",
            kind: ResultRow.sshHostKind)
        let testerRow = ResultRow(
            title: "Every 15 minutes", subtitle: "*/15 * * * *", iconKey: "dev_tester.cron", accessory: "Schedule",
            kind: ResultRow.devTesterKind)

        #expect(CommandSymbols.symbol(for: repoRow) == "folder.badge.gearshape")
        #expect(CommandSymbols.symbol(for: sshRow) == "network")
        #expect(CommandSymbols.symbol(for: testerRow) == "timer")
        #expect(kindLabel(for: ResultRow.gitRepoKind) == "Git Repository")
        #expect(kindLabel(for: ResultRow.sshHostKind) == "SSH Host")
        #expect(kindLabel(for: ResultRow.devTesterKind) == "Dev Tester")

        for listName in ["folder_browse", "large_files", "git_repos", "ssh_hosts", "dev_tester"] {
            #expect(ActionExecutor.knownListNames.contains(listName))
        }
    }
}
