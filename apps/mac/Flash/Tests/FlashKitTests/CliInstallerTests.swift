import Foundation
import Testing

@testable import FlashKit

@Suite("CliInstaller")
struct CliInstallerTests {
    @Test("links helper into target directory and updates existing symlink")
    func linksAndUpdatesSymlink() throws {
        let fm = FileManager.default
        let root = fm.temporaryDirectory.appending(path: "flash-cli-installer-\(UUID().uuidString)")
        try fm.createDirectory(at: root, withIntermediateDirectories: true)
        defer { try? fm.removeItem(at: root) }

        let helper = root.appending(path: "flash")
        try Data("#!/bin/sh\n".utf8).write(to: helper)
        let binDir = root.appending(path: "bin", directoryHint: .isDirectory)

        let first = CliInstaller.install(
            helperURL: helper,
            into: binDir,
            pathEnvironment: "\(binDir.path):/usr/bin"
        )
        guard case .installed(let linkURL, let targetURL, let onPath) = first else {
            Issue.record("expected installed, got \(first)")
            return
        }
        #expect(onPath == true)
        #expect(linkURL.lastPathComponent == "flash")
        #expect(targetURL.resolvingSymlinksInPath() == helper.resolvingSymlinksInPath())
        let dest = try fm.destinationOfSymbolicLink(atPath: linkURL.path)
        #expect(dest == targetURL.path)

        // Re-installing replaces an existing symlink cleanly.
        let second = CliInstaller.install(
            helperURL: helper,
            into: binDir,
            pathEnvironment: "/usr/bin"
        )
        guard case .installed(_, _, let secondOnPath) = second else {
            Issue.record("expected reinstall ok, got \(second)")
            return
        }
        #expect(secondOnPath == false)
    }

    @Test("refuses to overwrite a regular file")
    func refusesRegularFile() throws {
        let fm = FileManager.default
        let root = fm.temporaryDirectory.appending(path: "flash-cli-conflict-\(UUID().uuidString)")
        try fm.createDirectory(at: root, withIntermediateDirectories: true)
        defer { try? fm.removeItem(at: root) }

        let helper = root.appending(path: "helper-flash")
        try Data("#!/bin/sh\n".utf8).write(to: helper)
        let binDir = root.appending(path: "bin", directoryHint: .isDirectory)
        try fm.createDirectory(at: binDir, withIntermediateDirectories: true)
        try Data("existing".utf8).write(to: binDir.appending(path: "flash"))

        let result = CliInstaller.install(helperURL: helper, into: binDir, pathEnvironment: "")
        guard case .failed = result else {
            Issue.record("expected failure for regular file, got \(result)")
            return
        }
    }

    @Test("fails cleanly when helper binary is missing")
    func missingHelperFails() {
        let missing = FileManager.default.temporaryDirectory
            .appending(path: "no-such-flash-helper-\(UUID().uuidString)")
        let result = CliInstaller.install(helperURL: missing, into: missing.deletingLastPathComponent())
        guard case .failed = result else {
            Issue.record("expected failure for missing helper, got \(result)")
            return
        }
    }
}
