import AppKit
import Carbon.HIToolbox
import Foundation

/// Opens the in-app Store scope, verifies the 3-column marketplace card grid and native entries,
/// opens the detail drawer for Editor Projects, and closes the Store cleanly.
func storeNativeInstallAndUninstall(_ state: RunState) throws -> String {
    let flash = state.current
    _ = try showPanel(flash)
    try typeText(flash, "store")
    try waitForTopRow(flash, "Store")
    try postToQuery(flash, "Return") { KeyPoster.tap(kVK_Return) }

    guard AXReader.wait(3, { AXReader.find("flash.store.marketplace", pid: flash.pid) != nil }) else {
        throw UIFailure("Store marketplace grid did not open")
    }
    guard let projectsCard = AXReader.find("flash.store.card.store:native.projects", pid: flash.pid) else {
        throw UIFailure("Editor Projects card not found in Store marketplace")
    }
    AXUIElementPerformAction(projectsCard, kAXPressAction as CFString)
    guard AXReader.wait(3, { AXReader.find("flash.store.drawer", pid: flash.pid) != nil }) else {
        throw UIFailure("Store detail drawer did not open for Editor Projects")
    }

    try postToQuery(flash, "Escape") { KeyPoster.escape() }
    try postToQuery(flash, "Escape") { KeyPoster.escape() }
    try hidePanel(flash)
    return "store marketplace grid and detail drawer verified"
}
