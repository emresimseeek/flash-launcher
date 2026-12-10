import AppKit
import ApplicationServices
import Carbon.HIToolbox
import Foundation

/// First ceiling for template expansion latency (ms) from key to last post (including caret steps).
private let templateDateLatencyBudgetMs = 40.0
/// First ceiling for `{clipboard}` template latency (ms) typed right after copying.
private let templateClipboardLatencyBudgetMs = 50.0
/// Number of timed runs per template latency check.
private let templateLatencyRuns = 20

private func localIsoDate() -> String {
    let formatter = DateFormatter()
    formatter.calendar = Calendar(identifier: .gregorian)
    formatter.locale = Locale(identifier: "en_US_POSIX")
    formatter.timeZone = .autoupdatingCurrent
    formatter.dateFormat = "yyyy-MM-dd"
    return formatter.string(from: Date())
}

private func selectedRange(in doc: TextDocument) -> CFRange? {
    guard let element = AXReader.focusedElement(ofPID: doc.pid) else { return nil }
    var raw: CFTypeRef?
    guard AXUIElementCopyAttributeValue(element, kAXSelectedTextRangeAttribute as CFString, &raw) == .success,
        let raw, CFGetTypeID(raw) == AXValueGetTypeID()
    else { return nil }
    var range = CFRange(location: 0, length: 0)
    guard AXValueGetValue(raw as! AXValue, .cfRange, &range) else { return nil }
    return range
}

private func assertDateBracketCaret(_ doc: TextDocument, before: String, after: String) throws -> String {
    let expectedA = "D:\(before)[]"
    let expectedB = "D:\(after)[]"
    guard doc.waitForText(3, { $0 == expectedA || $0 == expectedB }) else {
        throw UIFailure("expected \(expectedA) or \(expectedB), got \(doc.text.suffix(40))")
    }
    let landed = doc.text
    let wantLocation = landed.utf16.count - 1
    guard
        AXReader.wait(
            2,
            {
                guard let r = selectedRange(in: doc) else { return false }
                return r.length == 0 && r.location == wantLocation
            })
    else {
        let got = selectedRange(in: doc).map { "\($0.location)+\($0.length)" } ?? "nil"
        throw UIFailure("caret not between brackets: expected \(wantLocation)+0, got \(got)")
    }
    try doc.post("x") { try KeyPoster.text("x") }
    let withX = String(landed.dropLast()) + "x]"
    guard doc.waitForText(2, { $0 == withX }) else {
        throw UIFailure("typing x after caret placement gave \(doc.text.suffix(40))")
    }
    return landed
}

func templateTypesTheDateAndPlacesTheCaret(_ state: RunState) throws -> String {
    let flash = state.current
    let editor = try SettingsDriver.open(flash)
    defer { try? editor.close() }
    for (name, keyword, text) in [
        ("Date Template", "hhdt", "D:{date format=\"yyyy-MM-dd\"}[{cursor}]"),
        ("Clip Template", "hhcb", "<{clipboard}>"),
    ] {
        if let refused = try editor.add(name: name, keyword: keyword, text: text) {
            throw UIFailure("\(keyword) was refused: \(refused)")
        }
    }
    try editor.close()

    let doc = try openDocument(state, "template-date.txt")
    defer { doc.close() }
    let before = localIsoDate()
    let seen = flash.timing.lines(prefix: "expand ").count
    try doc.post("hhdt") { try KeyPoster.text("hhdt") }
    let after = localIsoDate()
    _ = try assertDateBracketCaret(doc, before: before, after: after)
    _ = try expandLine(flash, after: seen)

    var samples: [Double] = []
    for _ in 0..<templateLatencyRuns {
        try doc.post("space") { try KeyPoster.text(" ") }
        let count = flash.timing.lines(prefix: "expand ").count
        try doc.post("hhd") { try KeyPoster.text("hhd") }
        let last = clock_gettime_nsec_np(CLOCK_UPTIME_RAW)
        KeyPoster.tap(kVK_ANSI_T)
        let line = try expandLine(flash, after: count)
        guard let tLast = line["t_last"].flatMap(UInt64.init) else {
            throw UIFailure("expand line without t_last")
        }
        samples.append(ms(Int64(tLast) - Int64(last)))
    }
    let summary = "template_date_median_ms=\(fmt(median(samples))) max_ms=\(fmt(samples.max() ?? 0))"
    guard median(samples) <= templateDateLatencyBudgetMs else {
        throw UIFailure("template date latency \(summary)")
    }
    return summary
}

func templateInsertsTheClipboard(_ state: RunState) throws -> String {
    let flash = state.current
    let doc = try openDocument(state, "template-clip.txt")
    defer { doc.close() }
    let clipValue = "Kasım 29"
    PasteboardGuard.write(clipValue)
    let seen = flash.timing.lines(prefix: "expand ").count
    try doc.post("hhcb") { try KeyPoster.text("hhcb") }
    guard doc.waitForText(3, { $0 == "<\(clipValue)>" }) else {
        throw UIFailure("clipboard template gave \(doc.text.suffix(40))")
    }
    _ = try expandLine(flash, after: seen)

    var samples: [Double] = []
    for index in 0..<templateLatencyRuns {
        try doc.post("space") { try KeyPoster.text(" ") }
        PasteboardGuard.write("\(clipValue) #\(index)")
        let count = flash.timing.lines(prefix: "expand ").count
        try doc.post("hhc") { try KeyPoster.text("hhc") }
        let last = clock_gettime_nsec_np(CLOCK_UPTIME_RAW)
        KeyPoster.tap(kVK_ANSI_B)
        let line = try expandLine(flash, after: count)
        guard let tLast = line["t_last"].flatMap(UInt64.init) else {
            throw UIFailure("expand line without t_last")
        }
        samples.append(ms(Int64(tLast) - Int64(last)))
    }
    let summary = "template_clip_median_ms=\(fmt(median(samples))) max_ms=\(fmt(samples.max() ?? 0))"
    guard median(samples) <= templateClipboardLatencyBudgetMs else {
        throw UIFailure("template clipboard latency \(summary)")
    }
    return summary
}

func templatePastesFromThePanel(_ state: RunState) throws -> String {
    let flash = state.current
    let doc = try openDocument(state, "template-panel.txt")
    defer { doc.close() }
    let before = localIsoDate()
    _ = try showPanel(flash)
    try typeText(flash, "hhdt")
    try waitForTopRow(flash, "Date Template")
    try postToQuery(flash, "Enter") { KeyPoster.tap(kVK_Return) }
    let after = localIsoDate()
    let landed = try assertDateBracketCaret(doc, before: before, after: after)
    return "landed=\(landed.count)"
}
