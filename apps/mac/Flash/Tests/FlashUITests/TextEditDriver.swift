import AppKit
import ApplicationServices
import Carbon.HIToolbox
import Foundation

/// Runs `/usr/bin/open` with `arguments` and waits for it to exit.
func runOpen(_ arguments: [String]) throws {
    let open = Process()
    open.executableURL = URL(filePath: "/usr/bin/open")
    open.arguments = arguments
    try open.run()
    open.waitUntilExit()
}

/// Polls up to `seconds` for a window titled `title` owned by any process matching `executable`.
func waitForWindow(executable: String, title: String, seconds: Double) -> (pid: pid_t, window: AXUIElement)? {
    var found: (pid: pid_t, window: AXUIElement)?
    _ = AXReader.wait(seconds) {
        for pid in RunningProcess.pids(ofExecutable: executable) {
            if let window = AXReader.windows(pid: pid).first(where: { AXReader.string($0, kAXTitleAttribute) == title })
            {
                found = (pid, window)
                return true
            }
        }
        return false
    }
    return found
}

/// One scratch TextEdit document a step owns; closed without asking at the end of the step.
struct TextDocument {
    /// Deadline for TextEdit to finish saving a scratch document before closing.
    private static let saveTimeoutSeconds: Double = 2
    /// Deadline for TextEdit to come to the front when reactivated.
    private static let activateTimeoutSeconds: Double = 5

    let pid: pid_t
    let window: AXUIElement
    let name: String
    let fileURL: URL

    /// The text area's value.
    var text: String {
        AXReader.focusedElement(ofPID: pid).flatMap { AXReader.string($0, kAXValueAttribute) } ?? ""
    }

    var isFrontAndFocused: Bool {
        AXReader.frontmostPID() == pid
            && AXReader.focusedWindow(ofPID: pid).flatMap { AXReader.string($0, kAXTitleAttribute) } == name
    }

    /// Posts only while this document has the keyboard, so no key reaches another app.
    func post(_ what: String, _ body: () throws -> Void) throws {
        guard isFrontAndFocused else {
            throw UIFailure("\(name) is not the front, focused document; not posting \(what)")
        }
        try body()
    }

    func waitForText(_ seconds: Double = AXReader.defaultWaitSeconds, _ match: (String) -> Bool) -> Bool {
        AXReader.wait(seconds) { match(text) }
    }

    /// Brings the document back to the front (another app or a Flash window took it).
    func activate() -> Bool {
        let app = AXUIElementCreateApplication(pid)
        _ = AXUIElementSetAttributeValue(app, kAXFrontmostAttribute as CFString, kCFBooleanTrue)
        _ = AXUIElementPerformAction(window, kAXRaiseAction as CFString)
        NSRunningApplication(processIdentifier: pid)?.activate()
        return AXReader.wait(Self.activateTimeoutSeconds) { isFrontAndFocused }
    }

    /// Saves (the scratch file) and closes, so TextEdit never asks whether to keep the changes and
    /// no sheet blocks the next document.
    func close() {
        if activate() {
            let expected = text
            try? post("Cmd+S") { KeyPoster.command(kVK_ANSI_S) }
            _ = AXReader.wait(Self.saveTimeoutSeconds) {
                (try? String(contentsOf: fileURL, encoding: .utf8)) == expected
            }
        }
        _ = press(window, kAXCloseButtonAttribute)
        _ = AXReader.wait(AXReader.defaultWaitSeconds) {
            !AXReader.windows(pid: pid).contains { AXReader.string($0, kAXTitleAttribute) == name }
        }
    }
}

/// Opens `<scratch>/<name>` in TextEdit and waits until it is the front, focused document.
func openDocument(_ state: RunState, _ name: String, contents: String = "") throws -> TextDocument {
    let openTimeoutSeconds: Double = 10
    let focusTimeoutSeconds: Double = 5
    let file = state.scratch.path(name)
    try contents.write(to: file, atomically: true, encoding: .utf8)
    let before = RunningProcess.pids(ofExecutable: textEditExecutable)
    try runOpen(["-a", "TextEdit", file.path(percentEncoded: false)])
    let found = waitForWindow(executable: textEditExecutable, title: name, seconds: openTimeoutSeconds)
    noteStarted(state, executable: textEditExecutable, before: before)
    guard let found else { throw UIFailure("TextEdit's \(name) did not appear within \(Int(openTimeoutSeconds)) s") }
    let document = TextDocument(pid: found.pid, window: found.window, name: name, fileURL: file)
    if !document.isFrontAndFocused {
        _ = document.activate()
    }
    guard AXReader.wait(focusTimeoutSeconds, { document.isFrontAndFocused }) else {
        document.close()
        throw UIFailure("\(name) is not the front, focused document")
    }
    return document
}

/// Starts a fresh TextEdit instance (`open -n -a TextEdit`) with `names` as scratch documents and
/// returns its pid and documents. Caller terminates `pid` in `defer`.
func openDocumentsInNewInstance(
    _ state: RunState,
    names: [String],
    contents: String = "switch windows test"
) throws -> (pid: pid_t, docs: [TextDocument]) {
    let openTimeoutSeconds: Double = 10
    var files: [URL] = []
    for name in names {
        let file = state.scratch.path(name)
        try contents.write(to: file, atomically: true, encoding: .utf8)
        files.append(file)
    }
    let before = Set(RunningProcess.pids(ofExecutable: textEditExecutable))
    try runOpen(["-n", "-a", "TextEdit"] + files.map { $0.path(percentEncoded: false) })
    var newPID: pid_t = 0
    _ = AXReader.wait(openTimeoutSeconds) {
        let after = Set(RunningProcess.pids(ofExecutable: textEditExecutable))
        if let pid = after.subtracting(before).first {
            newPID = pid
            return true
        }
        return false
    }
    guard newPID > 0 else {
        throw UIFailure("new TextEdit instance did not start within \(Int(openTimeoutSeconds)) s")
    }
    noteStarted(state, executable: textEditExecutable, before: Array(before))
    var docs: [TextDocument] = []
    let ready = AXReader.wait(openTimeoutSeconds) {
        let wins = AXReader.windows(pid: newPID)
        var matched: [TextDocument] = []
        for (name, file) in zip(names, files) {
            guard let win = wins.first(where: { AXReader.string($0, kAXTitleAttribute) == name }) else {
                return false
            }
            matched.append(TextDocument(pid: newPID, window: win, name: name, fileURL: file))
        }
        docs = matched
        return true
    }
    guard ready else {
        AppUnderTest.terminate(newPID)
        throw UIFailure("new TextEdit instance did not show all scratch documents: \(names)")
    }
    return (newPID, docs)
}
