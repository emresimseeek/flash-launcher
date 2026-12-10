import AppKit
import ApplicationServices
import Foundation

/// Matches a 24-hour (`HH:MM`) or 12-hour (`H:MM AM`/`PM`) clock value copied by Enter on a time row.
private let copiedClockPattern = #"^\d{1,2}:\d{2}( (AM|PM))?$"#

private func topRowKind(_ flash: LaunchedFlash) -> String? {
    guard let kind = selectableRows(flash).first?.kind else { return nil }
    return AXReader.string(kind, kAXValueAttribute)
}

private func hasCalculatorRow(_ flash: LaunchedFlash) -> Bool {
    selectableRows(flash).contains { row in
        row.kind.flatMap { AXReader.string($0, kAXValueAttribute) } == "Calculator"
    }
}

func calculatorReadsUnitsAndZones(_ flash: LaunchedFlash) throws -> String {
    let expectedMiles =
        Locale.autoupdatingCurrent.decimalSeparator == ","
        ? "3,10685596119 mi"
        : "3.10685596119 mi"
    _ = try showPanel(flash)
    try typeText(flash, "5 km in mi")
    try waitForTopRow(flash, expectedMiles)
    guard AXReader.wait({ topRowKind(flash) == "Calculator" }) else {
        throw UIFailure("unit conversion row kind is \(topRowKind(flash) ?? "none"), expected Calculator")
    }

    try clearQuery(flash)
    try typeText(flash, "time in utc")
    guard
        AXReader.wait(
            3,
            {
                topRowKind(flash) == "Calculator"
                    && (AXReader.topRowTitle(pid: flash.pid)?.contains("(UTC)") == true)
            })
    else {
        throw UIFailure("time in utc did not show a Calculator row with (UTC)")
    }

    try postToQuery(flash, "Enter") { KeyPoster.enter() }
    _ = AXReader.wait({ AXReader.panel(pid: flash.pid) == nil })
    guard
        AXReader.wait({
            guard let copied = NSPasteboard.general.string(forType: .string) else { return false }
            return copied.range(of: copiedClockPattern, options: .regularExpression) != nil
        })
    else {
        throw UIFailure("copied clock value did not match expected HH:MM / H:MM AM|PM format")
    }

    _ = try showPanel(flash)
    let nonCalcQueries = ["time", "today", "3d"]
    for query in nonCalcQueries {
        try clearQuery(flash)
        guard AXReader.wait(2, { AXReader.queryValue(pid: flash.pid) == "" }) else {
            throw UIFailure("clearQuery did not empty the search field")
        }
        let beforeBlocks = flash.timing.lines(prefix: "rows ").count
        try typeText(flash, query)
        guard
            AXReader.wait(
                3,
                {
                    AXReader.queryValue(pid: flash.pid) == query
                        && flash.timing.lines(prefix: "rows ").count > beforeBlocks
                })
        else {
            throw UIFailure("no search block arrived for non-calc query")
        }
        if hasCalculatorRow(flash) {
            throw UIFailure("unexpected Calculator row for non-calc query")
        }
    }
    try hidePanel(flash)
    return "rejected=\(nonCalcQueries.count)"
}

func calculatorHistoryScope(_ flash: LaunchedFlash) throws -> String {
    _ = try showPanel(flash)
    try typeText(flash, "12*7")
    try waitForTopRow(flash, "84")
    try postToQuery(flash, "Enter") { KeyPoster.enter() }
    _ = AXReader.wait({ AXReader.panel(pid: flash.pid) == nil })
    guard AXReader.wait({ NSPasteboard.general.string(forType: .string) == "84" }) else {
        throw UIFailure("12*7 did not copy 84 to clipboard")
    }

    _ = try showPanel(flash)
    try typeText(flash, "Calculator History")
    try waitForTopRow(flash, "Calculator History")
    try postToQuery(flash, "Enter") { KeyPoster.enter() }

    guard
        AXReader.wait(
            3,
            {
                guard let row = selectableRows(flash).first else { return false }
                let title = AXReader.string(row.title, kAXValueAttribute)
                let texts = AXReader.texts(under: row.row, depth: AXReader.rowSearchDepth)
                return title == "84" && texts.contains("12*7")
            })
    else {
        throw UIFailure("Calculator History did not list 84 with subtitle 12*7 on top")
    }

    try postToQuery(flash, "Cmd+Backspace") { KeyPoster.commandBackspace() }
    guard
        AXReader.wait(
            3,
            {
                selectableRows(flash).first.flatMap {
                    AXReader.string($0.title, kAXValueAttribute)
                } != "84"
            })
    else {
        throw UIFailure("Cmd+Backspace did not remove 84 from Calculator History")
    }

    try postToQuery(flash, "Esc") { KeyPoster.escape() }
    try hidePanel(flash)
    return "ok"
}
