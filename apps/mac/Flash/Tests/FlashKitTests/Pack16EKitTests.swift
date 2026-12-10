import AppKit
import FlashCore
import Testing

@testable import FlashKit

@Suite struct Pack16EKitTests {
    @Test @MainActor func scopesSymbolsAndListNamesMatchContract() {
        #expect(LauncherController.searchScope(for: .shortcutCheatsheet) == .shortcutCheatsheet)
        #expect(LauncherController.searchScope(for: .otp) == .otp)
        #expect(SessionScope.shortcutCheatsheet.allowsEmptyQuery)
        #expect(SessionScope.otp.allowsEmptyQuery)

        for key in ["navigation.shortcut_cheatsheet", "security.otp", "otp.account", "otp.code"] {
            let symbol = CommandSymbols.symbol(forIconKey: key)
            #expect(symbol != CommandSymbols.fallbackSymbol, "\(key) missing symbol")
            #expect(NSImage(systemSymbolName: symbol, accessibilityDescription: nil) != nil, "\(symbol)")
        }

        for listName in ["shortcut_cheatsheet", "otp"] {
            #expect(ActionExecutor.knownListNames.contains(listName))
        }
    }
}
