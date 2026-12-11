import AppKit
import FlashCore
import Testing

@testable import FlashKit

@Suite struct Pack16CKitTests {
    @Test @MainActor func scopesSymbolsAndListNamesMatchContract() {
        #expect(LauncherController.searchScope(for: .docker) == .docker)
        #expect(LauncherController.searchScope(for: .pasteStack) == .pasteStack)
        #expect(SessionScope.docker.allowsEmptyQuery)
        #expect(SessionScope.pasteStack.allowsEmptyQuery)

        for key in ["dev.docker", "clipboard.paste_stack", "clipboard.paste_stack_next"] {
            let symbol = CommandSymbols.symbol(forIconKey: key)
            #expect(CommandSymbols.ownSymbol(forIconKey: key) != nil, "\(key) missing symbol")
            #expect(NSImage(systemSymbolName: symbol, accessibilityDescription: nil) != nil, "\(symbol)")
        }

        for listName in ["docker", "paste_stack"] {
            #expect(ActionExecutor.knownListNames.contains(listName))
        }
    }
}
