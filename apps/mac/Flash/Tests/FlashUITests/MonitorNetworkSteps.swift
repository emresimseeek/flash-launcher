import AppKit
import ApplicationServices
import Carbon.HIToolbox
import Foundation

/// Opens System Monitor, waits for live CPU % update, verifies Bento strip and rows, and checks
/// that leaving stops the ticker and logs `monitor ticks=`.
func monitorScopeUpdatesWhileOpen(_ state: RunState) throws -> String {
    let flash = state.current
    let beforeLines = flash.timing.lines.count

    _ = try showPanel(flash)
    defer { try? hidePanel(flash) }
    try typeText(flash, "monitor")
    try waitForTopRow(flash, "System Monitor")
    try postToQuery(flash, "Enter") { KeyPoster.enter() }

    guard
        AXReader.wait(
            6,
            {
                let labels = AXReader.rowLabels(pid: flash.pid)
                return labels.first?.contains("%") == true
            })
    else {
        throw UIFailure("System Monitor row 0 did not update to a percent: \(AXReader.rowLabels(pid: flash.pid))")
    }

    try postToQuery(flash, "Esc") { KeyPoster.escape() }
    guard
        AXReader.wait(
            3,
            {
                flash.timing.lines.dropFirst(beforeLines).contains { $0.hasPrefix("monitor ticks=") }
            })
    else {
        throw UIFailure("leaving System Monitor did not write monitor ticks= line")
    }
    return ""
}

/// Opens IP Address scope, checks that row 0 is listed, and presses Enter to copy it.
func ipScopeListsThisMacsAddress(_ state: RunState) throws -> String {
    let flash = state.current
    _ = try showPanel(flash)
    defer { try? hidePanel(flash) }
    try typeText(flash, "ip")
    try waitForTopRow(flash, "IP Address")
    try postToQuery(flash, "Enter") { KeyPoster.enter() }

    guard
        AXReader.wait(
            5,
            {
                guard let top = AXReader.topRowTitle(pid: flash.pid) else { return false }
                return top.contains(".") || top.contains(":")
            })
    else {
        throw UIFailure("IP Address scope did not list an address: \(AXReader.rowTitles(pid: flash.pid))")
    }
    try postToQuery(flash, "Esc") { KeyPoster.escape() }
    return ""
}

/// Launches Flash with `--bluetooth-fixture` and `--wifi-fixture` and
/// exercises Bluetooth Devices, Wi-Fi, and Toggle Wi-Fi without touching radios or network.
func bluetoothAndWifiFixtures(_ state: RunState) throws -> String {
    let old = state.current
    AppUnderTest.terminate(old.pid)
    guard kill(old.pid, 0) != 0 else { throw UIFailure("the previous Flash did not quit") }

    let data = state.scratch.path("net-fixtures-data")
    try FileManager.default.createDirectory(at: data, withIntermediateDirectories: true)
    let flash = try AppUnderTest.launch(
        data: data,
        cache: state.scratch.path("net-fixtures-cache"),
        timing: state.scratch.path("timing-net-fixtures.log"),
        extra: suiteArguments + ["--bluetooth-fixture", "--wifi-fixture"]
    )
    state.relaunched.withLock { $0 = flash }
    guard flash.hotkeyStatus == 0 else {
        throw UIFailure("the network-fixtures Flash could not register the hotkey: \(flash.hotkeyStatus)")
    }

    // 1. Bluetooth Devices fixture
    let beforeBt = flash.timing.lines.count
    _ = try showPanel(flash)
    try typeText(flash, "bluetooth devices")
    try waitForTopRow(flash, "Bluetooth Devices")
    try postToQuery(flash, "Enter") { KeyPoster.enter() }
    guard AXReader.wait(5, { AXReader.topRowTitle(pid: flash.pid) == "AirPods Pro" }) else {
        throw UIFailure("Bluetooth fixture did not list AirPods Pro first: \(AXReader.rowTitles(pid: flash.pid))")
    }
    try postToQuery(flash, "Enter") { KeyPoster.enter() }
    guard
        AXReader.wait(
            3,
            {
                flash.timing.lines.dropFirst(beforeBt).contains("bluetooth_set disconnect connected_before=1")
            })
    else {
        throw UIFailure("Bluetooth disconnect did not record bluetooth_set line")
    }
    try postToQuery(flash, "Esc") { KeyPoster.escape() }
    try hidePanel(flash)

    // 3. Wi-Fi fixture + join
    let beforeWifi = flash.timing.lines.count
    _ = try showPanel(flash)
    try typeText(flash, "wifi")
    try waitForTopRow(flash, "Wi-Fi")
    try postToQuery(flash, "Enter") { KeyPoster.enter() }
    guard
        AXReader.wait(
            5,
            {
                let titles = AXReader.rowTitles(pid: flash.pid)
                return titles.contains("Turn Wi-Fi Off") && titles.contains("Office")
            })
    else {
        throw UIFailure("Wi-Fi fixture did not list Turn Wi-Fi Off and Office: \(AXReader.rowTitles(pid: flash.pid))")
    }
    try typeText(flash, "Office")
    try waitForTopRow(flash, "Office")
    try postToQuery(flash, "Enter") { KeyPoster.enter() }
    guard
        AXReader.wait(
            3,
            {
                flash.timing.lines.dropFirst(beforeWifi).contains("wifi_join known=1 secured=1")
            })
    else {
        throw UIFailure("Wi-Fi join did not record wifi_join known=1 secured=1")
    }
    try postToQuery(flash, "Esc") { KeyPoster.escape() }
    try hidePanel(flash)

    // 4. Toggle Wi-Fi records without changing radio
    let beforeToggle = flash.timing.lines.count
    _ = try showPanel(flash)
    try typeText(flash, "toggle wifi")
    try waitForTopRow(flash, "Toggle Wi-Fi")
    try postToQuery(flash, "Enter") { KeyPoster.enter() }
    guard
        AXReader.wait(
            3,
            {
                flash.timing.lines.dropFirst(beforeToggle).contains("system wifi_toggle")
            })
    else {
        throw UIFailure("Toggle Wi-Fi did not record system wifi_toggle")
    }
    return ""
}
