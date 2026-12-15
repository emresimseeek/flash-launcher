import AppKit
import FlashCore
import Foundation
import Testing

@testable import FlashKit

private final class FakeUpdateTransport: UpdateTransport, @unchecked Sendable {
    var getHandler: ((URL, String?) throws -> UpdateHTTPResponse)?
    var downloadHandler: ((URL, URL) throws -> Void)?
    private(set) var receivedETags: [String?] = []
    private(set) var downloadedURLs: [URL] = []

    func get(url: URL, etag: String?, userAgent: String) async throws -> UpdateHTTPResponse {
        receivedETags.append(etag)
        guard let handler = getHandler else { throw URLError(.badURL) }
        return try handler(url, etag)
    }

    func download(url: URL, to destination: URL, userAgent: String) async throws {
        downloadedURLs.append(url)
        if let handler = downloadHandler {
            try handler(url, destination)
        } else {
            try Data("fake-dmg-bytes".utf8).write(to: destination)
        }
    }
}

private struct FakeUpdateVerifier: UpdateVerifying {
    let errorToThrow: UpdateVerificationError?
    let appName: String

    init(errorToThrow: UpdateVerificationError? = nil, appName: String = "Flash.app") {
        self.errorToThrow = errorToThrow
        self.appName = appName
    }

    func verifyAndStage(
        dmgURL: URL,
        expectedSHA256: String,
        expectedChannel: AppReleaseChannel,
        expectedTeamID: String,
        workingDir: URL
    ) throws -> URL {
        if let errorToThrow { throw errorToThrow }
        let staged = workingDir.appending(path: appName, directoryHint: .isDirectory)
        try FileManager.default.createDirectory(at: staged, withIntermediateDirectories: true)
        return staged
    }
}

private final class FakeUpdateInstaller: UpdateInstalling, @unchecked Sendable {
    var errorToThrow: UpdateVerificationError?
    private(set) var replacedPairs: [(URL, URL)] = []

    func replaceBundle(currentBundleURL: URL, with stagedAppURL: URL) throws {
        if let errorToThrow { throw errorToThrow }
        replacedPairs.append((currentBundleURL, stagedAppURL))
    }
}

@MainActor
@Suite struct UpdateTests {
    private static let sampleSHA = String(repeating: "a", count: 64)

    @Test func semVerParsesStrictStableTagsAndRejectsPrerelease() {
        #expect(SemVer(parsing: "v0.1.0") == SemVer(parsing: "0.1.0"))
        #expect(SemVer(parsing: "v0.2.0")! > SemVer(parsing: "v0.1.9")!)
        #expect(SemVer(parsing: "v0.1.1")! > SemVer(parsing: "v0.1.0")!)
        #expect(SemVer(parsing: "v0.2.0-nightly.1") == nil)
        #expect(SemVer(parsing: "v0.3.3-nightly.20261215.42") == nil)
        #expect(SemVer(parsing: "nightly") == nil)
    }

    @Test func releaseVersionOrdersDatedNightliesAndStableReleases() throws {
        let stable032 = try #require(ReleaseVersion(parsing: "0.3.2"))
        let nightly41 = try #require(ReleaseVersion(parsing: "0.3.3-nightly.20261215.41"))
        let nightly42 = try #require(ReleaseVersion(parsing: "v0.3.3-nightly.20261215.42"))
        let stable033 = try #require(ReleaseVersion(parsing: "v0.3.3"))

        #expect(stable032 < nightly41)
        #expect(nightly41 < nightly42)
        #expect(nightly41 < stable033)
        #expect(nightly42 < stable033)
        #expect(nightly42.text == "0.3.3-nightly.20261215.42")
        #expect(nightly42.isPrerelease)
        #expect(!stable033.isPrerelease)

        let run9 = try #require(ReleaseVersion(parsing: "v0.3.3-nightly.20261215.9"))
        let run10 = try #require(ReleaseVersion(parsing: "v0.3.3-nightly.20261215.10"))
        let nextDay = try #require(ReleaseVersion(parsing: "v0.3.3-nightly.20261216.1"))
        #expect(run9 < run10)
        #expect(run10 < nextDay)

        #expect(ReleaseVersion(parsing: "nightly") == nil)
        #expect(ReleaseVersion(parsing: "v0.3.3-") == nil)
        #expect(ReleaseVersion(parsing: "v0.3.3-nightly..1") == nil)
        #expect(ReleaseVersion(parsing: "v0.3.3+build.1") == nil)
    }

    @Test func checksumsParserHandlesStandardAndBinaryLines() {
        let hash1 = String(repeating: "1", count: 64)
        let hash2 = String(repeating: "f", count: 64)
        let text = """
            \(hash1)  Flash-v0.2.0-macos-arm64.dmg
            \(hash2) *Flash-nightly-macos-arm64.dmg
            invalid-line
            """
        let parsed = ChecksumsParser.parse(text)
        #expect(parsed["Flash-v0.2.0-macos-arm64.dmg"] == hash1)
        #expect(parsed["Flash-nightly-macos-arm64.dmg"] == hash2)
        #expect(parsed.count == 2)
    }

    @Test func urlGuardAllowsOnlyGitHubHTTPS() {
        let apiURL = URL(string: "https://api.github.com/repos/emresimseeek/flash-launcher/releases/latest")!
        let sumsURL = URL(
            string: "https://github.com/emresimseeek/flash-launcher/releases/download/v0.2.0/SHA256SUMS.txt")!
        #expect(UpdateURLGuard.isAllowed(apiURL))
        #expect(UpdateURLGuard.isAllowed(sumsURL))
        #expect(UpdateURLGuard.isAllowed(URL(string: "https://objects.githubusercontent.com/abc")!))
        #expect(!UpdateURLGuard.isAllowed(URL(string: "http://github.com/emresimseeek/flash-launcher")!))
        #expect(!UpdateURLGuard.isAllowed(URL(string: "https://evil.example.com/Flash.dmg")!))
    }

    @Test func stableChannelIgnoresPrereleaseAndDownloadsNewerStable() async throws {
        let store = MemoryStore()
        let timers = ManualTimers()
        let transport = FakeUpdateTransport()
        let base = "https://github.com/emresimseeek/flash-launcher/releases/download/v0.2.0"
        let dmgURL = URL(string: "\(base)/Flash-v0.2.0-macos-arm64.dmg")!
        let sumsURL = URL(string: "\(base)/SHA256SUMS.txt")!

        let releaseJSON = """
            {
              "tag_name": "v0.2.0",
              "prerelease": false,
              "body": "## 0.2.0\\n- Faster search",
              "assets": [
                {"name": "Flash-v0.2.0-macos-arm64.dmg", "browser_download_url": "\(dmgURL.absoluteString)"},
                {"name": "SHA256SUMS.txt", "browser_download_url": "\(sumsURL.absoluteString)"}
              ]
            }
            """
        transport.getHandler = { url, _ in
            if url == sumsURL {
                return UpdateHTTPResponse(
                    statusCode: 200, etag: nil,
                    data: Data("\(Self.sampleSHA)  Flash-v0.2.0-macos-arm64.dmg\n".utf8))
            }
            return UpdateHTTPResponse(statusCode: 200, etag: "\"etag-v020\"", data: Data(releaseJSON.utf8))
        }

        let installer = FakeUpdateInstaller()
        let fakeApp = URL(filePath: "/Applications/Flash.app")
        let service = UpdateService(
            channel: .stable,
            currentVersion: "0.1.0",
            currentCommit: "abc1234",
            bundleURL: fakeApp,
            store: store,
            timers: timers,
            transport: transport,
            verifier: FakeUpdateVerifier(),
            installer: installer)

        await service.performCheck(userInitiated: false)
        let ready = try #require(service.state.readyUpdate)
        #expect(ready.version == "0.2.0")
        #expect(ready.channel == .stable)
        #expect(ready.sha256 == Self.sampleSHA)
        #expect(ready.releaseNotes.contains("Faster search"))
        #expect(store.string(forKey: UpdateService.etagStorePrefix + "stable") == "\"etag-v020\"")

        var relaunchedURL: URL?
        service.onRelaunch = { relaunchedURL = $0 }
        service.installReadyUpdate()
        #expect(await eventually { relaunchedURL == fakeApp })
        #expect(installer.replacedPairs.count == 1)
        #expect(store.string(forKey: UpdateService.installedDigestStorePrefix + "stable") == Self.sampleSHA)
    }

    @Test func stableChannelRefusesPrereleasePayload() async {
        let store = MemoryStore()
        let transport = FakeUpdateTransport()
        let releaseJSON = """
            {
              "tag_name": "v0.2.0",
              "prerelease": true,
              "assets": []
            }
            """
        transport.getHandler = { _, _ in
            UpdateHTTPResponse(statusCode: 200, etag: nil, data: Data(releaseJSON.utf8))
        }
        let service = UpdateService(
            channel: .stable,
            currentVersion: "0.1.0",
            store: store,
            timers: ManualTimers(),
            transport: transport,
            verifier: FakeUpdateVerifier(),
            installer: FakeUpdateInstaller())
        await service.performCheck(userInitiated: true)
        #expect(service.state == .upToDate)
        #expect(transport.downloadedURLs.isEmpty)
    }

    @Test func etag304UsesZeroDownloads() async {
        let store = MemoryStore()
        store.set("\"etag-1\"", forKey: UpdateService.etagStorePrefix + "stable")
        let transport = FakeUpdateTransport()
        transport.getHandler = { _, etag in
            #expect(etag == "\"etag-1\"")
            return UpdateHTTPResponse(statusCode: 304, etag: etag, data: Data())
        }
        let service = UpdateService(
            channel: .stable,
            currentVersion: "0.1.0",
            store: store,
            timers: ManualTimers(),
            transport: transport,
            verifier: FakeUpdateVerifier(),
            installer: FakeUpdateInstaller())
        await service.performCheck(userInitiated: false)
        #expect(service.state == .idle)
        #expect(transport.downloadedURLs.isEmpty)
    }

    @Test func verifierFailureBlocksUpdateAndCleansUp() async {
        let store = MemoryStore()
        let transport = FakeUpdateTransport()
        let base = "https://github.com/emresimseeek/flash-launcher/releases/download/v0.2.0"
        let dmgURL = URL(string: "\(base)/Flash-v0.2.0-macos-arm64.dmg")!
        let sumsURL = URL(string: "\(base)/SHA256SUMS.txt")!
        let releaseJSON = """
            {
              "tag_name": "v0.2.0",
              "prerelease": false,
              "assets": [
                {"name": "Flash-v0.2.0-macos-arm64.dmg", "browser_download_url": "\(dmgURL.absoluteString)"},
                {"name": "SHA256SUMS.txt", "browser_download_url": "\(sumsURL.absoluteString)"}
              ]
            }
            """
        transport.getHandler = { url, _ in
            if url == sumsURL {
                return UpdateHTTPResponse(
                    statusCode: 200, etag: nil,
                    data: Data("\(Self.sampleSHA)  Flash-v0.2.0-macos-arm64.dmg\n".utf8))
            }
            return UpdateHTTPResponse(statusCode: 200, etag: nil, data: Data(releaseJSON.utf8))
        }
        let service = UpdateService(
            channel: .stable,
            currentVersion: "0.1.0",
            store: store,
            timers: ManualTimers(),
            transport: transport,
            verifier: FakeUpdateVerifier(errorToThrow: .channelMismatch(found: "nightly", expected: "stable")),
            installer: FakeUpdateInstaller())
        await service.performCheck(userInitiated: true)
        let expectedMsg = UpdateVerificationError.channelMismatch(found: "nightly", expected: "stable").userMessage
        #expect(service.state == .failed(expectedMsg))
    }

    @Test func nightlySkipsWhenInstalledDigestOrCommitMatches() async {
        let store = MemoryStore()
        let transport = FakeUpdateTransport()
        let base = "https://github.com/emresimseeek/flash-launcher/releases/download/nightly"
        let dmgURL = URL(string: "\(base)/Flash-nightly-macos-arm64.dmg")!
        let sumsURL = URL(string: "\(base)/SHA256SUMS.txt")!
        let releaseJSON = """
            [
              {
                "tag_name": "nightly",
                "prerelease": true,
                "target_commitish": "9dc8943a00000000000000000000000000000000",
                "assets": [
                  {"name": "Flash-nightly-macos-arm64.dmg", "browser_download_url": "\(dmgURL.absoluteString)"},
                  {"name": "SHA256SUMS.txt", "browser_download_url": "\(sumsURL.absoluteString)"}
                ]
              }
            ]
            """
        transport.getHandler = { url, _ in
            if url == sumsURL {
                return UpdateHTTPResponse(
                    statusCode: 200, etag: nil,
                    data: Data("\(Self.sampleSHA)  Flash-nightly-macos-arm64.dmg\n".utf8))
            }
            return UpdateHTTPResponse(statusCode: 200, etag: nil, data: Data(releaseJSON.utf8))
        }
        let service = UpdateService(
            channel: .nightly,
            currentVersion: "0.1.0",
            currentCommit: "9dc8943",
            store: store,
            timers: ManualTimers(),
            transport: transport,
            verifier: FakeUpdateVerifier(appName: "Flash Nightly.app"),
            installer: FakeUpdateInstaller())
        await service.performCheck(userInitiated: true)
        #expect(service.state == .upToDate)
        #expect(transport.downloadedURLs.isEmpty)
    }

    @Test func stable032IgnoresDatedNightlyPrerelease() async {
        for prereleaseFlag in [true, false] {
            let store = MemoryStore()
            let transport = FakeUpdateTransport()
            let tag = "v0.3.3-nightly.20261215.42"
            let base = "https://github.com/emresimseeek/flash-launcher/releases/download/\(tag)"
            let dmgURL = URL(string: "\(base)/Flash-\(tag)-macos-arm64.dmg")!
            let sumsURL = URL(string: "\(base)/SHA256SUMS.txt")!
            let releaseJSON = """
                {
                  "tag_name": "\(tag)",
                  "prerelease": \(prereleaseFlag ? "true" : "false"),
                  "assets": [
                    {"name": "Flash-\(tag)-macos-arm64.dmg", "browser_download_url": "\(dmgURL.absoluteString)"},
                    {"name": "SHA256SUMS.txt", "browser_download_url": "\(sumsURL.absoluteString)"}
                  ]
                }
                """
            transport.getHandler = { _, _ in
                UpdateHTTPResponse(statusCode: 200, etag: nil, data: Data(releaseJSON.utf8))
            }
            let service = UpdateService(
                channel: .stable,
                currentVersion: "0.3.2",
                store: store,
                timers: ManualTimers(),
                transport: transport,
                verifier: FakeUpdateVerifier(),
                installer: FakeUpdateInstaller())
            await service.performCheck(userInitiated: true)
            #expect(service.state == .upToDate)
            #expect(transport.downloadedURLs.isEmpty)
        }
    }

    @Test func nightlyDatedInstallUpgradesToNewerDatedNightlyAndPreservesChannelIsolation() async throws {
        let tag42 = "v0.3.3-nightly.20261215.42"
        let base42 = "https://github.com/emresimseeek/flash-launcher/releases/download/\(tag42)"
        let dmg42URL = URL(string: "\(base42)/Flash-\(tag42)-macos-arm64.dmg")!
        let sums42URL = URL(string: "\(base42)/SHA256SUMS.txt")!

        let releasesJSON = """
            [
              {
                "tag_name": "v0.3.4-nightly.20261216.99",
                "prerelease": true,
                "draft": true,
                "assets": [
                  {"name": "Flash-v0.3.4-nightly.20261216.99-macos-arm64.dmg", "browser_download_url": "\(base42)/draft.dmg"},
                  {"name": "SHA256SUMS.txt", "browser_download_url": "\(sums42URL.absoluteString)"}
                ]
              },
              {
                "tag_name": "v0.3.3",
                "prerelease": false,
                "draft": false,
                "assets": [
                  {"name": "Flash-v0.3.3-macos-arm64.dmg", "browser_download_url": "https://github.com/emresimseeek/flash-launcher/releases/download/v0.3.3/Flash-v0.3.3-macos-arm64.dmg"},
                  {"name": "SHA256SUMS.txt", "browser_download_url": "https://github.com/emresimseeek/flash-launcher/releases/download/v0.3.3/SHA256SUMS.txt"}
                ]
              },
              {
                "tag_name": "\(tag42)",
                "prerelease": true,
                "draft": false,
                "target_commitish": "9efc221000000000000000000000000000000000",
                "body": "## What's Changed\\n- New nightly build",
                "assets": [
                  {"name": "Flash-\(tag42)-macos-arm64.dmg", "browser_download_url": "\(dmg42URL.absoluteString)"},
                  {"name": "SHA256SUMS.txt", "browser_download_url": "\(sums42URL.absoluteString)"}
                ]
              },
              {
                "tag_name": "v0.3.3-nightly.20261215.41",
                "prerelease": true,
                "draft": false,
                "assets": [
                  {"name": "Flash-v0.3.3-nightly.20261215.41-macos-arm64.dmg", "browser_download_url": "\(base42)/old.dmg"},
                  {"name": "SHA256SUMS.txt", "browser_download_url": "\(sums42URL.absoluteString)"}
                ]
              },
              {
                "tag_name": "nightly",
                "prerelease": true,
                "draft": false,
                "assets": [
                  {"name": "Flash-nightly-macos-arm64.dmg", "browser_download_url": "https://github.com/emresimseeek/flash-launcher/releases/download/nightly/Flash-nightly-macos-arm64.dmg"},
                  {"name": "SHA256SUMS.txt", "browser_download_url": "https://github.com/emresimseeek/flash-launcher/releases/download/nightly/SHA256SUMS.txt"}
                ]
              }
            ]
            """

        // 0.3.3-nightly.20261215.41 upgrades to v0.3.3-nightly.20261215.42 (ignoring draft, stable v0.3.3, older .41, and legacy nightly).
        let transport = FakeUpdateTransport()
        transport.getHandler = { url, _ in
            if url == sums42URL {
                return UpdateHTTPResponse(
                    statusCode: 200, etag: nil,
                    data: Data("\(Self.sampleSHA)  Flash-\(tag42)-macos-arm64.dmg\n".utf8))
            }
            #expect(url == AppReleaseChannel.nightly.releaseEndpoint)
            return UpdateHTTPResponse(statusCode: 200, etag: "\"etag-n42\"", data: Data(releasesJSON.utf8))
        }
        let service = UpdateService(
            channel: .nightly,
            currentVersion: "0.3.3-nightly.20261215.41",
            currentCommit: "1111111",
            store: MemoryStore(),
            timers: ManualTimers(),
            transport: transport,
            verifier: FakeUpdateVerifier(appName: "Flash Nightly.app"),
            installer: FakeUpdateInstaller())
        await service.performCheck(userInitiated: true)
        let ready = try #require(service.state.readyUpdate)
        #expect(ready.tag == tag42)
        #expect(ready.version == "0.3.3-nightly.20261215.42")
        #expect(ready.channel == .nightly)
        #expect(transport.downloadedURLs == [dmg42URL])

        // Already on 0.3.3-nightly.20261215.42 stays up to date and never downgrades or cross-installs stable v0.3.3.
        let sameTransport = FakeUpdateTransport()
        sameTransport.getHandler = { _, _ in
            UpdateHTTPResponse(statusCode: 200, etag: nil, data: Data(releasesJSON.utf8))
        }
        let currentService = UpdateService(
            channel: .nightly,
            currentVersion: "0.3.3-nightly.20261215.42",
            currentCommit: "2222222",
            store: MemoryStore(),
            timers: ManualTimers(),
            transport: sameTransport,
            verifier: FakeUpdateVerifier(appName: "Flash Nightly.app"),
            installer: FakeUpdateInstaller())
        await currentService.performCheck(userInitiated: true)
        #expect(currentService.state == .upToDate)
        #expect(sameTransport.downloadedURLs.isEmpty)
    }

    @Test func legacyNightlyInstallsUpgradeCleanlyToDatedNightly() async throws {
        let tag42 = "v0.3.3-nightly.20261215.42"
        let base42 = "https://github.com/emresimseeek/flash-launcher/releases/download/\(tag42)"
        let dmg42URL = URL(string: "\(base42)/Flash-\(tag42)-macos-arm64.dmg")!
        let sums42URL = URL(string: "\(base42)/SHA256SUMS.txt")!
        let releasesJSON = """
            [
              {
                "tag_name": "\(tag42)",
                "prerelease": true,
                "draft": false,
                "target_commitish": "9efc221000000000000000000000000000000000",
                "assets": [
                  {"name": "Flash-\(tag42)-macos-arm64.dmg", "browser_download_url": "\(dmg42URL.absoluteString)"},
                  {"name": "SHA256SUMS.txt", "browser_download_url": "\(sums42URL.absoluteString)"}
                ]
              },
              {
                "tag_name": "nightly",
                "prerelease": true,
                "draft": false,
                "assets": [
                  {"name": "Flash-nightly-macos-arm64.dmg", "browser_download_url": "https://github.com/emresimseeek/flash-launcher/releases/download/nightly/Flash-nightly-macos-arm64.dmg"},
                  {"name": "SHA256SUMS.txt", "browser_download_url": "https://github.com/emresimseeek/flash-launcher/releases/download/nightly/SHA256SUMS.txt"}
                ]
              }
            ]
            """

        // Covers both existing legacy nightly bundles stamped with Cargo.toml version ("0.3.2")
        // and any build carrying a literal "nightly" version string.
        for legacyVersion in ["0.3.2", "nightly"] {
            let transport = FakeUpdateTransport()
            transport.getHandler = { url, _ in
                if url == sums42URL {
                    return UpdateHTTPResponse(
                        statusCode: 200, etag: nil,
                        data: Data("\(Self.sampleSHA)  Flash-\(tag42)-macos-arm64.dmg\n".utf8))
                }
                return UpdateHTTPResponse(statusCode: 200, etag: nil, data: Data(releasesJSON.utf8))
            }
            let service = UpdateService(
                channel: .nightly,
                currentVersion: legacyVersion,
                currentCommit: "old1234",
                store: MemoryStore(),
                timers: ManualTimers(),
                transport: transport,
                verifier: FakeUpdateVerifier(appName: "Flash Nightly.app"),
                installer: FakeUpdateInstaller())
            await service.performCheck(userInitiated: true)
            let ready = try #require(service.state.readyUpdate)
            #expect(ready.tag == tag42)
            #expect(ready.version == "0.3.3-nightly.20261215.42")
            #expect(transport.downloadedURLs == [dmg42URL])
        }
    }

    @Test func nightlyFooterPillAndTopHomeUpdateRowBehaveCleanly() {
        let view = PanelContentView()
        view.setReleaseChannel(.stable, commit: nil)
        #expect(view.footerNightlyPill.isHidden)

        view.setReleaseChannel(.nightly, commit: "9dc8943")
        #expect(!view.footerNightlyPill.isHidden)
        #expect(!view.footerCommitLabel.isHidden)
        view.frame = NSRect(x: 0, y: 0, width: PanelMetrics.width, height: PanelMetrics.height)
        view.show(.list)
        view.layoutSubtreeIfNeeded()
        // With no mark disc in the corner, the status pill opens the footer at the content inset.
        #expect(view.footerNightlyPill.frame.minX == CGFloat(FlashTokens.Launcher.contentInset))

        // When leading metadata owns the left footer, the nightly channel pill yields cleanly.
        view.setFooterLeading("Hex #F5B041")
        #expect(view.footerNightlyPill.isHidden)
        view.setFooterLeading(nil)
        #expect(!view.footerNightlyPill.isHidden)

        // Staged updates surface as the top row of the empty home list (like What's New), not in the footer.
        let layoutWithout = HomeLayout(rowCount: 2, sections: HomeSections(flashRows: 0, pinned: 0, suggested: 2))
        #expect(layoutWithout.lines.first == .header("Suggested"))

        let layoutWith = HomeLayout(
            rowCount: 2,
            sections: HomeSections(flashRows: 0, pinned: 0, suggested: 2),
            updateReady: (title: "Update Available", subtitle: "Flash v0.1.7 — Restart to install"))
        #expect(
            layoutWith.lines.first
                == .updateReady(title: "Update Available", subtitle: "Flash v0.1.7 — Restart to install"))
        #expect(layoutWith.lines[1] == .header("Suggested"))
    }

    @Test func launcherControllerTopUpdateRowNavigationInstallAndHideOnType() {
        let f = ControllerFixture()
        f.core.state.withLock {
            $0.homeSections = HomeSections(flashRows: 0, pinned: 0, suggested: 2)
        }
        f.session.deliver(
            FakeBlock(
                queryNo: f.session.latestQueryNo,
                blockNo: 1,
                rows: [
                    ResultRow(title: "Safari", kind: ResultRow.appKind),
                    ResultRow(title: "Terminal", kind: ResultRow.appKind),
                ],
                identities: [
                    RowIdentity(plugin: 1, slot: 0),
                    RowIdentity(plugin: 1, slot: 1),
                ]))
        f.controller.show()

        let staged = ReadyUpdate(
            version: "0.1.7",
            tag: "v0.1.7",
            channel: .stable,
            sha256: Self.sampleSHA,
            releaseNotes: "## 0.1.7",
            stagedAppURL: URL(filePath: "/tmp/Flash.app"),
            workingDirURL: URL(filePath: "/tmp"))
        var installed = 0
        f.controller.onInstallUpdate = { installed += 1 }
        f.controller.setUpdateReady(staged)

        #expect(
            f.controller.layout.lines.first
                == .updateReady(
                    title: "Update Available",
                    subtitle: "Flash v0.1.7 — Restart to install"))
        #expect(f.controller.content.table.selectedRow == 0)
        #expect(f.controller.content.enterButton.accessibilityLabel() == "Install & Restart, ↵")

        let field = f.controller.content.field
        let editor = (field.currentEditor() as? NSTextView) ?? NSTextView()
        // Down arrow moves off the update row onto the first regular result row.
        _ = f.controller.control(field, textView: editor, doCommandBy: #selector(NSResponder.moveDown(_:)))
        #expect(f.controller.content.table.selectedRow != 0)
        #expect(f.controller.content.enterButton.accessibilityLabel() != "Install & Restart, ↵")

        // Up arrow returns cleanly to the top Update Available row.
        _ = f.controller.control(field, textView: editor, doCommandBy: #selector(NSResponder.moveUp(_:)))
        #expect(f.controller.content.table.selectedRow == 0)
        #expect(f.controller.content.enterButton.accessibilityLabel() == "Install & Restart, ↵")

        // Enter on the top Update Available row invokes onInstallUpdate.
        _ = f.controller.control(field, textView: editor, doCommandBy: #selector(NSResponder.insertNewline(_:)))
        #expect(installed == 1)

        // Reopening on empty Home highlights the update row again; typing hides it cleanly.
        f.controller.show()
        #expect(f.controller.content.table.selectedRow == 0)
        f.controller.content.field.stringValue = "saf"
        f.textChanged()
        #expect(!f.controller.hasUpdateHomeRow)
        f.session.deliver(
            FakeBlock(
                queryNo: f.session.latestQueryNo,
                blockNo: 2,
                rows: [ResultRow(title: "Safari", kind: ResultRow.appKind)],
                identities: [RowIdentity(plugin: 1, slot: 0)]))
        #expect(
            f.controller.layout.lines.first
                != .updateReady(
                    title: "Update Available",
                    subtitle: "Flash v0.1.7 — Restart to install"))
    }
}

/// A manual "Check for Updates" always ends with one `onManualCheckFinished`; background polls never
/// report, and a ready update answers a second manual check without downloading again.
@MainActor
@Suite struct UpdateManualCheckTests {
    private static let sampleSHA = String(repeating: "b", count: 64)
    private static let base = "https://github.com/emresimseeek/flash-launcher/releases/download/v0.3.0"

    private func readyTransport() -> FakeUpdateTransport {
        let transport = FakeUpdateTransport()
        let dmgURL = URL(string: "\(Self.base)/Flash-v0.3.0-macos-arm64.dmg")!
        let sumsURL = URL(string: "\(Self.base)/SHA256SUMS.txt")!
        let releaseJSON = """
            {
              "tag_name": "v0.3.0",
              "prerelease": false,
              "body": "## 0.3.0",
              "assets": [
                {"name": "Flash-v0.3.0-macos-arm64.dmg", "browser_download_url": "\(dmgURL.absoluteString)"},
                {"name": "SHA256SUMS.txt", "browser_download_url": "\(sumsURL.absoluteString)"}
              ]
            }
            """
        transport.getHandler = { url, _ in
            if url == sumsURL {
                return UpdateHTTPResponse(
                    statusCode: 200, etag: nil, data: Data("\(Self.sampleSHA)  Flash-v0.3.0-macos-arm64.dmg\n".utf8))
            }
            return UpdateHTTPResponse(statusCode: 200, etag: nil, data: Data(releaseJSON.utf8))
        }
        return transport
    }

    private func service(_ transport: FakeUpdateTransport) -> UpdateService {
        UpdateService(
            channel: .stable, currentVersion: "0.1.0", currentCommit: "abc1234",
            bundleURL: URL(filePath: "/Applications/Flash.app"), store: MemoryStore(), timers: ManualTimers(),
            transport: transport, verifier: FakeUpdateVerifier(), installer: FakeUpdateInstaller())
    }

    @Test func manualCheckReportsUpToDate() async {
        let transport = FakeUpdateTransport()
        transport.getHandler = { _, _ in UpdateHTTPResponse(statusCode: 304, etag: nil, data: Data()) }
        let service = service(transport)
        var finished: [UpdateState] = []
        service.onManualCheckFinished = { finished.append($0) }
        await service.performCheck(userInitiated: true)
        #expect(finished == [.upToDate])
    }

    @Test func manualCheckReportsFailure() async {
        let transport = FakeUpdateTransport()
        transport.getHandler = { _, _ in UpdateHTTPResponse(statusCode: 500, etag: nil, data: Data()) }
        let service = service(transport)
        var finished: [UpdateState] = []
        service.onManualCheckFinished = { finished.append($0) }
        await service.performCheck(userInitiated: true)
        #expect(finished.count == 1)
        if case .failed = finished.first {
        } else {
            Issue.record("expected .failed, got \(finished)")
        }
    }

    @Test func manualCheckReportsReady() async {
        let service = service(readyTransport())
        var finished: [UpdateState] = []
        service.onManualCheckFinished = { finished.append($0) }
        await service.performCheck(userInitiated: true)
        #expect(finished.count == 1)
        #expect(finished.first?.readyUpdate?.version == "0.3.0")
    }

    @Test func backgroundChecksNeverReport() async {
        let transport = FakeUpdateTransport()
        transport.getHandler = { _, _ in UpdateHTTPResponse(statusCode: 500, etag: nil, data: Data()) }
        let service = service(transport)
        var finished: [UpdateState] = []
        service.onManualCheckFinished = { finished.append($0) }
        await service.performCheck(userInitiated: false)
        let ready = self.service(readyTransport())
        ready.onManualCheckFinished = { finished.append($0) }
        await ready.performCheck(userInitiated: false)
        #expect(ready.state.readyUpdate != nil)
        #expect(finished.isEmpty)
    }

    @Test func recheckWhileReadyReportsWithoutDownloadingAgain() async {
        let transport = readyTransport()
        let service = service(transport)
        await service.performCheck(userInitiated: false)
        #expect(service.state.readyUpdate != nil)
        let downloads = transport.downloadedURLs.count
        let gets = transport.receivedETags.count
        var finished: [UpdateState] = []
        service.onManualCheckFinished = { finished.append($0) }
        service.checkNow(userInitiated: true)
        #expect(finished.count == 1)
        #expect(finished.first?.readyUpdate?.version == "0.3.0")
        #expect(transport.downloadedURLs.count == downloads)
        #expect(transport.receivedETags.count == gets)
        service.checkNow(userInitiated: false)
        #expect(finished.count == 1)
    }
}
