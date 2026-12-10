import AppKit
import Carbon.HIToolbox
import Foundation

private func relaunchForWindowStep(
    _ state: RunState,
    name: String,
    config: String
) throws -> LaunchedFlash {
    let old = state.current
    AppUnderTest.terminate(old.pid)
    guard kill(old.pid, 0) != 0 else { throw UIFailure("previous Flash \(old.pid) did not exit") }
    let launched = try AppUnderTest.start(
        data: state.scratch.path("\(name)-data"),
        config: config + "\n" + filesConfig(state.mainTree),
        cache: state.scratch.path("\(name)-cache"),
        timing: state.scratch.path("\(name)-timing.log"),
        extra: suiteArguments + mainFilesArguments
    )
    state.relaunched.withLock { $0 = launched }
    return launched
}

/// Real-app step: verifies `[launcher] input_source_macos` switches to Turkish F on show and
/// restores ABC on hide, then switches from Turkish F to ABC and pastes a clip using the restored
/// Turkish F layout.
func layoutSwitchesAndComesBack(_ state: RunState) throws -> String {
    guard let turkishF = onMain({ LayoutSwitcher.turkishF() }) else {
        throw UIFailure("Turkish F keyboard layout is not installed")
    }
    guard let abc = onMain({ LayoutSwitcher.abcOrUS() }) else {
        throw UIFailure("ABC or US keyboard layout is not installed")
    }
    defer { onMain { _ = LayoutSwitcher.restore() } }
    try onMain {
        try LayoutSwitcher.select(abc)
        try LayoutSwitcher.enable(turkishF)
    }

    // Part 1: ABC active, Flash switches to Turkish F on show and restores ABC on hide.
    let cfg1 = baseConfig(home: "[launcher]\ninput_source_macos = \"\(turkishF.id)\"\n")
    let flash1 = try relaunchForWindowStep(state, name: "layout-switch-trf", config: cfg1)

    _ = try showPanel(flash1)
    guard AXReader.wait(2, { onMain { InputSource.current() == turkishF.id } }) else {
        throw UIFailure("Flash did not switch input source to Turkish F on show")
    }
    try hidePanel(flash1)
    guard AXReader.wait(2, { onMain { InputSource.current() == abc.id } }) else {
        throw UIFailure("Flash did not restore ABC input source on hide")
    }

    // Part 2: Turkish F active, Flash switches to ABC on show, then pastes a clip into TextEdit
    // after restoring Turkish F on hide.
    try onMain { try LayoutSwitcher.select(turkishF) }
    let cfg2 = baseConfig(home: "[launcher]\ninput_source_macos = \"\(abc.id)\"\n")
    let flash2 = try relaunchForWindowStep(state, name: "layout-switch-abc", config: cfg2)

    let clipText = "flash-layout-restore-paste"
    let beforeClip = flash2.timing.lines(prefix: "clip ").count
    PasteboardGuard.write(clipText)
    _ = flash2.timing.waitForLine("clip ", after: beforeClip, seconds: 3)

    let doc = try openDocument(state, "layout-paste.txt")
    defer { doc.close() }
    try openClipboardScope(flash2)
    guard AXReader.wait(2, { onMain { InputSource.current() == abc.id } }) else {
        throw UIFailure("Flash did not switch input source to ABC on show")
    }
    try waitForTopRow(flash2, clipText)
    try postToQuery(flash2, "Enter") { KeyPoster.enter() }
    guard doc.waitForText(3, { $0 == clipText }) else {
        throw UIFailure("paste after layout restore failed: \(doc.text)")
    }
    guard AXReader.wait(2, { onMain { InputSource.current() == turkishF.id } }) else {
        throw UIFailure("Flash did not restore Turkish F after paste")
    }
    return "switch=ok restore=ok paste=ok"
}

/// Real-app step: verifies `[launcher] show_on = "primary"` and `"active_window"` open the panel
/// on the expected display.
func showOnPolicies(_ state: RunState) throws -> String {
    let screens = onMain { NSScreen.screens.map(\.frame) }
    guard let primary = screens.first else {
        throw UIFailure("no screens available")
    }

    let flashPrimary = try relaunchForWindowStep(
        state, name: "show-on-primary", config: baseConfig(home: "[launcher]\nshow_on = \"primary\"\n"))

    _ = try showPanel(flashPrimary)
    guard let panelEl = AXReader.panel(pid: flashPrimary.pid), let frame = AXReader.frame(panelEl) else {
        throw UIFailure("primary policy panel frame could not be read")
    }
    let center = CGPoint(x: frame.midX, y: primary.maxY - frame.midY)
    guard primary.contains(center) else {
        throw UIFailure("primary policy panel center \(center) is outside primary screen \(primary)")
    }
    try hidePanel(flashPrimary)

    let doc = try openDocument(state, "show-on-active.txt")
    defer { doc.close() }
    let flashActive = try relaunchForWindowStep(
        state, name: "show-on-active", config: baseConfig(home: "[launcher]\nshow_on = \"active_window\"\n"))

    _ = try showPanel(flashActive)
    guard AXReader.panel(pid: flashActive.pid) != nil else {
        throw UIFailure("active_window policy did not show panel")
    }
    try hidePanel(flashActive)
    return "screens=\(screens.count) primary=ok active_window=ok"
}
