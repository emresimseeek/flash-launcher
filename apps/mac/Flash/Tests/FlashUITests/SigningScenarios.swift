import Carbon
import Darwin
import Foundation

/// Entitlement forbidden on release and notarized builds.
private let forbiddenGetTaskAllowKey = "com.apple.security.get-task-allow"

/// Status codes that pass the Automation permission probe without prompting.
private let allowedAutomationStatuses: Set<Int32> = [0, Int32(errAEEventWouldRequireUserConsent)]

/// Verifies the running Flash process carries the hardened runtime flag, the exact committed
/// entitlements (all true, no `get-task-allow`) and passing Automation probe codes.
func hardenedRuntimeAllowsAppleEvents(_ flash: LaunchedFlash) throws -> String {
    let flagsLine = try verifyHardenedRuntimeFlag(pid: flash.pid)
    let entitlementKeys = try verifyProcessEntitlements(pid: flash.pid)
    let automationLine = try verifyAutomationProbe(flash)
    return "flags=\(flagsLine) entitlements=\(entitlementKeys.joined(separator: ",")) \(automationLine)"
}

private func verifyHardenedRuntimeFlag(pid: pid_t) throws -> String {
    guard let output = runTool("/usr/bin/codesign", arguments: ["-dv", "+\(pid)"]), output.status == 0 else {
        throw UIFailure("codesign -dv failed for running Flash")
    }
    // Keep only the CodeDirectory line: other lines hold TeamIdentifier.
    guard
        let cdLine = output.stderr.split(separator: "\n").first(where: { $0.hasPrefix("CodeDirectory") }),
        let flagsToken = cdLine.split(separator: " ").first(where: { $0.hasPrefix("flags=") })
    else {
        throw UIFailure("codesign -dv produced no CodeDirectory flags for running Flash")
    }
    let flags = String(flagsToken)
    guard flags.contains("(runtime)") else {
        throw UIFailure("running Flash lacks the hardened runtime flag: \(flags)")
    }
    return flags
}

private func verifyProcessEntitlements(pid: pid_t) throws -> [String] {
    let expectedURL = URL(filePath: #filePath)
        .deletingLastPathComponent()
        .deletingLastPathComponent()
        .deletingLastPathComponent()
        .appending(path: "Bundle/Flash.entitlements")
    let expectedData = try Data(contentsOf: expectedURL)
    let expectedKeys = try parseTrueBooleanEntitlementKeys(from: expectedData, source: "Flash.entitlements")
    guard !expectedKeys.isEmpty else {
        throw UIFailure("Flash.entitlements has no entitlements")
    }
    guard
        let output = runTool("/usr/bin/codesign", arguments: ["-d", "--entitlements", "-", "--xml", "+\(pid)"]),
        output.status == 0
    else {
        throw UIFailure("codesign -d --entitlements failed for running Flash")
    }
    let actualKeys = try parseTrueBooleanEntitlementKeys(
        from: Data(output.stdout.utf8), source: "running process entitlements")
    guard !actualKeys.contains(forbiddenGetTaskAllowKey) else {
        throw UIFailure("running Flash carries forbidden entitlement \(forbiddenGetTaskAllowKey)")
    }
    guard actualKeys == expectedKeys else {
        throw UIFailure(
            "running Flash entitlements \(actualKeys.sorted()) differ from \(expectedKeys.sorted())")
    }
    return actualKeys.sorted()
}

private func parseTrueBooleanEntitlementKeys(from data: Data, source: String) throws -> Set<String> {
    guard !data.isEmpty else { return [] }
    let plist = try PropertyListSerialization.propertyList(from: data, options: [], format: nil)
    guard let dict = plist as? [String: Any] else {
        throw UIFailure("\(source) is not a dictionary property list")
    }
    var keys: Set<String> = []
    for (key, value) in dict {
        guard let flag = value as? Bool, flag else {
            throw UIFailure("\(source) has non-true entitlement value for \(key)")
        }
        keys.insert(key)
    }
    return keys
}

private func verifyAutomationProbe(_ flash: LaunchedFlash) throws -> String {
    guard AXReader.wait({ !flash.timing.lines(prefix: "automation finder=").isEmpty }),
        let line = flash.timing.lines(prefix: "automation finder=").first
    else {
        throw UIFailure("no automation probe line in timing log")
    }
    var rawValues: [String: String] = [:]
    for token in line.split(separator: " ").dropFirst() {
        let parts = token.split(separator: "=", maxSplits: 1)
        if parts.count == 2 {
            rawValues[String(parts[0])] = String(parts[1])
        }
    }
    try checkAutomationStatus(event: "finder", target: "Finder", rawValue: rawValues["finder"], failProcNotFound: true)
    for event in ["restart", "shut_down", "log_out"] {
        try checkAutomationStatus(
            event: event, target: "loginwindow", rawValue: rawValues[event], failProcNotFound: false)
    }
    return line
}

private func checkAutomationStatus(
    event: String, target: String, rawValue: String?, failProcNotFound: Bool
) throws {
    guard let raw = rawValue else {
        throw UIFailure("automation probe line missing \(event)")
    }
    if raw == "none" {
        throw UIFailure("macOS did not answer for \(event)")
    }
    guard let code = Int32(raw) else {
        throw UIFailure("automation probe line has non-numeric status for \(event): \(raw)")
    }
    if code == Int32(errAEEventNotPermitted) {
        throw UIFailure(
            "Flash may not send Apple events to \(target): allow it in System Settings > Privacy & Security > Automation"
        )
    }
    if failProcNotFound, code == Int32(procNotFound) {
        throw UIFailure("\(target) is not running")
    }
    guard allowedAutomationStatuses.contains(code) else {
        throw UIFailure("automation probe failed for \(event): status \(code)")
    }
}
