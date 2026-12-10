import Foundation

private func writeFixtureBundle(
    in appRoot: URL, folderName: String, bundleID: String, displayName: String, extraFiles: [(String, String)] = []
) throws {
    let bundle = appRoot.appending(path: folderName, directoryHint: .isDirectory)
    let contents = bundle.appending(path: "Contents", directoryHint: .isDirectory)
    let macOS = contents.appending(path: "MacOS", directoryHint: .isDirectory)
    try FileManager.default.createDirectory(at: macOS, withIntermediateDirectories: true)
    let plist = """
        <?xml version="1.0" encoding="UTF-8"?>
        <!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
        <plist version="1.0">
        <dict>
            <key>CFBundleIdentifier</key>
            <string>\(bundleID)</string>
            <key>CFBundleName</key>
            <string>\(displayName)</string>
            <key>CFBundleExecutable</key>
            <string>fixture</string>
            <key>CFBundlePackageType</key>
            <string>APPL</string>
        </dict>
        </plist>
        """
    try plist.write(to: contents.appending(path: "Info.plist"), atomically: true, encoding: .utf8)
    let execURL = macOS.appending(path: "fixture")
    try "#!/bin/sh\nexit 0\n".write(to: execURL, atomically: true, encoding: .utf8)
    try FileManager.default.setAttributes([.posixPermissions: 0o755], ofItemAtPath: execURL.path(percentEncoded: false))
    for (relPath, content) in extraFiles {
        let target = contents.appending(path: relPath)
        try FileManager.default.createDirectory(
            at: target.deletingLastPathComponent(), withIntermediateDirectories: true)
        try content.write(to: target, atomically: true, encoding: .utf8)
    }
}

private func writeVsCodeStateDB(at dbURL: URL, folders: [URL]) throws {
    try FileManager.default.createDirectory(at: dbURL.deletingLastPathComponent(), withIntermediateDirectories: true)
    let entries = folders.map { ["folderUri": "file://" + $0.path(percentEncoded: false)] }
    let payloadData = try JSONSerialization.data(withJSONObject: ["entries": entries])
    let payload = String(decoding: payloadData, as: UTF8.self).replacingOccurrences(of: "'", with: "''")
    let sql = """
        CREATE TABLE ItemTable (key TEXT UNIQUE ON CONFLICT REPLACE, value BLOB);
        INSERT INTO ItemTable (key, value) VALUES ('history.recentlyOpenedPathsList', '\(payload)');
        """
    let proc = Process()
    proc.executableURL = URL(filePath: "/usr/bin/sqlite3")
    proc.arguments = [dbURL.path(percentEncoded: false), sql]
    try proc.run()
    proc.waitUntilExit()
    guard proc.terminationStatus == 0 else {
        throw UIFailure("sqlite3 failed creating fixture DB with status \(proc.terminationStatus)")
    }
}

private func relaunchForIntegration(
    _ state: RunState, prefix: String, configSection: String, integrationHome: URL, appRoot: URL
) throws -> LaunchedFlash {
    let old = state.current
    AppUnderTest.terminate(old.pid)
    guard kill(old.pid, 0) != 0 else { throw UIFailure("previous Flash did not quit") }

    let data = state.scratch.path("\(prefix)-data")
    try FileManager.default.createDirectory(at: data, withIntermediateDirectories: true)
    let cfg = baseConfig() + "\n" + configSection
    try cfg.write(to: data.appending(path: "config.toml"), atomically: true, encoding: .utf8)

    let flash = try AppUnderTest.launch(
        data: data,
        cache: state.scratch.path("\(prefix)-cache"),
        timing: state.scratch.path("timing-\(prefix).log"),
        extra: suiteArguments + [
            "--integration-home", integrationHome.path(percentEncoded: false),
            "--app-root", appRoot.path(percentEncoded: false),
        ]
    )
    state.relaunched.withLock { $0 = flash }
    guard flash.hotkeyStatus == 0 else {
        throw UIFailure("\(prefix) Flash could not register hotkey: \(flash.hotkeyStatus)")
    }
    return flash
}

/// Real-app step: enters Search Projects against a fixture VS Code shared DB with two scratch
/// folders, checks both project rows appear, presses Enter, and confirms `open_in_app documents 1`
/// is recorded without launching any editor.
func projectsScopeListsAndRecordsOpen(_ state: RunState) throws -> String {
    let intHome = state.scratch.path("int-projects-home")
    let appRoot = state.scratch.path("int-projects-apps")
    let alpha = intHome.appending(path: "code/alpha_proj", directoryHint: .isDirectory)
    let beta = intHome.appending(path: "code/beta_proj", directoryHint: .isDirectory)
    try FileManager.default.createDirectory(at: alpha, withIntermediateDirectories: true)
    try FileManager.default.createDirectory(at: beta, withIntermediateDirectories: true)

    try writeFixtureBundle(
        in: appRoot,
        folderName: "Visual Studio Code.app",
        bundleID: "com.microsoft.VSCode",
        displayName: "Visual Studio Code",
        extraFiles: [
            ("Resources/app/product.json", #"{"nameShort":"Code","sharedDataFolderName":".vscode-shared"}"#)
        ]
    )
    let dbURL = intHome.appending(path: ".vscode-shared/sharedStorage/state.vscdb")
    try writeVsCodeStateDB(at: dbURL, folders: [alpha, beta])

    let flash = try relaunchForIntegration(
        state,
        prefix: "int-projects",
        configSection: "[projects]\nenabled = true\n",
        integrationHome: intHome,
        appRoot: appRoot
    )

    let beforeOpen = flash.timing.lines(prefix: "open_in_app ").count
    _ = try showPanel(flash)
    try typeText(flash, "search projects")
    try waitForTopRow(flash, "Search Projects", seconds: 5)
    try postToQuery(flash, "Enter") { KeyPoster.enter() }

    guard
        AXReader.wait(
            5,
            {
                let titles = AXReader.rowTitles(pid: flash.pid)
                return titles.contains("alpha_proj") && titles.contains("beta_proj")
            })
    else {
        throw UIFailure("Projects scope did not list both fixture projects; got \(AXReader.rowTitles(pid: flash.pid))")
    }

    try postToQuery(flash, "Enter") { KeyPoster.enter() }
    guard let line = flash.timing.waitForLine("open_in_app ", after: beforeOpen, seconds: 5) else {
        throw UIFailure("Enter on project row did not record open_in_app")
    }
    guard line == "open_in_app documents 1" else {
        throw UIFailure("expected 'open_in_app documents 1', got '\(line)'")
    }
    return "rows=2 recorded=\(line)"
}

/// Real-app step: enters Search Obsidian Notes against a fixture vault with three notes, types
/// "meet", verifies the Create Note row is last, and confirms activating it records `open_url obsidian`.
func obsidianScopeCreatesByURLRecord(_ state: RunState) throws -> String {
    let intHome = state.scratch.path("int-obsidian-home")
    let appRoot = state.scratch.path("int-obsidian-apps")
    let vault = intHome.appending(path: "PersonalVault", directoryHint: .isDirectory)
    try FileManager.default.createDirectory(at: vault, withIntermediateDirectories: true)
    try "# Meeting".write(to: vault.appending(path: "Meeting.md"), atomically: true, encoding: .utf8)
    try "# Ideas".write(to: vault.appending(path: "Ideas.md"), atomically: true, encoding: .utf8)
    try "# Todo".write(to: vault.appending(path: "Todo.md"), atomically: true, encoding: .utf8)

    try writeFixtureBundle(
        in: appRoot,
        folderName: "Obsidian.app",
        bundleID: "md.obsidian",
        displayName: "Obsidian"
    )
    let obsDir = intHome.appending(path: "Library/Application Support/obsidian", directoryHint: .isDirectory)
    try FileManager.default.createDirectory(at: obsDir, withIntermediateDirectories: true)
    let obsJSON = try JSONSerialization.data(
        withJSONObject: ["vaults": ["v1": ["path": vault.path(percentEncoded: false), "ts": 1000]]]
    )
    try obsJSON.write(to: obsDir.appending(path: "obsidian.json"))

    let flash = try relaunchForIntegration(
        state,
        prefix: "int-obsidian",
        configSection: "[obsidian]\nenabled = true\n",
        integrationHome: intHome,
        appRoot: appRoot
    )

    let beforeURL = flash.timing.lines(prefix: "open_url ").count
    _ = try showPanel(flash)
    try typeText(flash, "Search Obsidian")
    try waitForTopRow(flash, "Search Obsidian Notes", seconds: 5)
    try postToQuery(flash, "Enter") { KeyPoster.enter() }
    guard AXReader.wait(5, { AXReader.rowTitles(pid: flash.pid).contains("Meeting") }) else {
        throw UIFailure("Obsidian scope did not load notes; got \(AXReader.rowTitles(pid: flash.pid))")
    }

    try typeText(flash, "meet")
    let expectedCreate = "Create Note \u{201C}meet\u{201D}"
    guard
        AXReader.wait(
            5,
            {
                let titles = AXReader.rowTitles(pid: flash.pid).filter { !$0.isEmpty }
                return titles.contains("Meeting") && titles.last == expectedCreate
            })
    else {
        throw UIFailure("expected Create Note last; got \(AXReader.rowTitles(pid: flash.pid))")
    }

    // Move to the Create Note row (last selectable row) and press Enter.
    let selectableCount = AXReader.selectableTitles(pid: flash.pid).count
    for target in 1..<selectableCount {
        try postToQuery(flash, "Down") { KeyPoster.down() }
        _ = AXReader.wait(1, { (try? AXReader.selectedRowNumber(pid: flash.pid)) == target })
    }
    try postToQuery(flash, "Enter") { KeyPoster.enter() }
    guard let line = flash.timing.waitForLine("open_url ", after: beforeURL, seconds: 5) else {
        throw UIFailure("Enter on Create Note did not record open_url")
    }
    guard line == "open_url obsidian" else {
        throw UIFailure("expected 'open_url obsidian', got '\(line)'")
    }
    return "create_last=true recorded=\(line)"
}
