import ApplicationServices
import Carbon.HIToolbox
import Foundation

/// Opens Settings > App Actions on a helper Flash running with `--automation-override denied`
/// and verifies Finder's row, the Open Automation Settings button, and the timing lines.
func appActionsPageShowsTheState(_ state: RunState) throws -> String {
    let secondary = try launchSecondFlash(
        state, "app-actions-page", combo: "ctrl+alt+shift+cmd+F12",
        extra: ["--automation-override", "denied", "--settings-store", "memory"])
    defer { stopSecondFlash(state, secondary) }

    let readMark = secondary.timing.lines(prefix: "automation read ").count
    let askMark = secondary.timing.lines(prefix: "automation ask ").count
    let window = try openSettings(secondary) { flash in
        KeyPoster.hyper(kVK_F12)
        guard AXReader.wait({ AXReader.panel(pid: flash.pid) != nil && AXReader.queryIsFocused(pid: flash.pid) }) else {
            throw UIFailure("Hyper+F12 did not show the helper panel within 2 s")
        }
    }
    try showSettingsPage("app-actions", in: window)

    guard let finderRow = AXReader.find("flash.appactions.row.finder", under: window, depth: AXReader.windowSearchDepth)
    else {
        throw UIFailure("App Actions page has no Finder row")
    }
    let rowTexts = AXReader.texts(under: finderRow, depth: SettingsDriver.settingsSearchDepth)
    guard rowTexts.contains(where: { $0.contains("Empty Trash") }) else {
        throw UIFailure("Finder row does not list Empty Trash: \(rowTexts)")
    }
    guard
        AXReader.wait(
            3,
            {
                guard
                    let stateEl = AXReader.find(
                        "flash.appactions.row.finder.state", under: finderRow,
                        depth: SettingsDriver.settingsSearchDepth)
                else { return false }
                let texts = AXReader.texts(under: stateEl, depth: 4)
                return texts.contains("Not allowed")
                    || AXReader.string(stateEl, kAXValueAttribute) == "Not allowed"
                    || AXReader.string(stateEl, kAXTitleAttribute) == "Not allowed"
            })
    else {
        let texts = AXReader.texts(under: finderRow, depth: SettingsDriver.settingsSearchDepth)
        throw UIFailure("Finder row did not reach Not allowed: \(texts)")
    }
    guard AXReader.find("flash.appactions.open-pane", under: window, depth: AXReader.windowSearchDepth) != nil else {
        throw UIFailure("App Actions page has no Open Automation Settings button")
    }

    let readLines = Array(secondary.timing.lines(prefix: "automation read ").dropFirst(readMark))
    guard !readLines.isEmpty else {
        throw UIFailure("no automation read timing line recorded after opening App Actions")
    }
    guard readLines.allSatisfy({ $0.contains("state=denied") }) else {
        throw UIFailure("unexpected automation read state: \(readLines)")
    }
    let askLines = Array(secondary.timing.lines(prefix: "automation ask ").dropFirst(askMark))
    guard askLines.isEmpty else {
        throw UIFailure("unexpected automation ask line while viewing page: \(askLines)")
    }
    try? closeSettings(secondary)
    return "finder=Not allowed reads=\(readLines.count)"
}

/// Verifies Step 3 of the 4-step welcome onboarding shows the three optional permission cards
/// without triggering any `automation read` timing line while the welcome window is open.
func appActionsRowInWelcome(_ state: RunState) throws -> String {
    let secondary = try launchSecondFlash(
        state, "welcome-app-actions", combo: "ctrl+alt+shift+cmd+F12",
        extra: ["--welcome", "show", "--access-override", "denied", "--settings-store", "memory"])
    defer { stopSecondFlash(state, secondary) }

    var window: AXUIElement?
    guard
        AXReader.wait(
            3,
            {
                window = AXReader.window(pid: secondary.pid, identifier: "flash.welcome")
                return window != nil
            }), let window
    else {
        throw UIFailure("the welcome window is not visible within 3 s")
    }
    try advanceWelcomeToPermissions(in: window, depth: AXReader.windowSearchDepth)
    for cardID in ["flash.welcome.typing", "flash.welcome.clipboard", "flash.welcome.files"] {
        guard AXReader.find(cardID, under: window, depth: AXReader.windowSearchDepth) != nil else {
            throw UIFailure("the welcome permissions step is missing \(cardID)")
        }
    }
    let readLines = secondary.timing.lines(prefix: "automation read ")
    guard readLines.isEmpty else {
        throw UIFailure("welcome window triggered automation read lines: \(readLines)")
    }
    return "cards=3 reads=0"
}
