import AppKit
import FlashCore
import Testing

@testable import FlashKit

@Suite struct Pack16BKitTests {
    @Test @MainActor func scopesSymbolsAndListNamesMatchContract() {
        #expect(LauncherController.searchScope(for: .fileBuffer) == .fileBuffer)
        #expect(LauncherController.searchScope(for: .batchRename) == .batchRename)
        #expect(SessionScope.fileBuffer.allowsEmptyQuery)
        #expect(SessionScope.batchRename.allowsEmptyQuery)

        for key in ["files.buffer", "files.batch_rename"] {
            let symbol = CommandSymbols.symbol(forIconKey: key)
            #expect(symbol != CommandSymbols.fallbackSymbol, "\(key) missing symbol")
            #expect(NSImage(systemSymbolName: symbol, accessibilityDescription: nil) != nil, "\(symbol)")
        }

        for listName in ["file_buffer", "batch_rename"] {
            #expect(ActionExecutor.knownListNames.contains(listName))
        }
    }
}
