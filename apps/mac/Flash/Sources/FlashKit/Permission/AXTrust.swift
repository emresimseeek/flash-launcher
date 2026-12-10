// The prompt key is imported as a mutable global, which strict concurrency refuses to read. The
// framework writes it once and never changes it, so this one file reads it without the check.
@preconcurrency import ApplicationServices

/// `AXIsProcessTrustedWithOptions` with `kAXTrustedCheckOptionPrompt`: "Prompting occurs
/// asynchronously and does not affect the return value."
@MainActor
func promptForAccessibilityTrust() {
    let options = [kAXTrustedCheckOptionPrompt.takeUnretainedValue() as String: true] as CFDictionary
    _ = AXIsProcessTrustedWithOptions(options)
}
