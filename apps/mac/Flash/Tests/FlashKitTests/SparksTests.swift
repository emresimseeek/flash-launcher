import AppKit
import FlashCore
import Foundation
import Testing

@testable import FlashKit

@MainActor
private final class SparksTestActivator: AppActivator {
    func activate() {}
    func activateIgnoringOtherApps() {}
    func setRegularPolicy(_ regular: Bool) {}
}

@MainActor
private final class SparksCoreFixture {
    let scratch: Scratch
    let repoURL: URL
    let core: Core
    let controller: SparksController
    var eventCount = 0

    init(_ name: String) throws {
        scratch = Scratch(name)
        repoURL = scratch.url.appending(path: "repo")
        try FileManager.default.createDirectory(at: repoURL, withIntermediateDirectories: true)
        try """
        { "mcpServers": { "stitch": { "url": "https://stitch.example.com/mcp" } } }
        """.write(to: repoURL.appending(path: ".mcp.json"), atomically: true, encoding: .utf8)

        let box = SparksEventBox()
        core = try Core(
            dataDirectory: scratch.url.appending(path: "data"),
            decimalSeparator: .dot,
            features: [.agents],
            hostServices: AppHostServices(secrets: MemorySecretStore())
        ) { event in
            if case .agentsChanged = event { box.fire?() }
        }
        controller = SparksController(core: core, log: RecordingLogSink())
        box.fire = { [weak self] in
            self?.eventCount += 1
            self?.controller.coreChanged()
        }
    }
}

@MainActor
private final class SparksEventBox {
    var fire: (@MainActor () -> Void)?
}

@Suite("Flash Sparks Workspace & Controller")
@MainActor
struct SparksTests {
    @Test("controller manages projects, threads, mode/effort, PR link, and repo .mcp.json SHA-256 trust")
    func sparksLifecycle() throws {
        let f = try SparksCoreFixture("sparks-lifecycle")
        f.controller.ensureLoaded()
        #expect(f.controller.isEnabled)

        let project = try #require(
            f.controller.addProject(rootPath: f.repoURL.path(percentEncoded: false), worktreeMode: "in_place")
        )
        #expect(f.controller.projects.count == 1)

        // Repo .mcp.json starts untrusted until explicitly approved by SHA-256 hash.
        let mcp0 = try #require(f.controller.projectMcpStatus(projectId: project.id))
        #expect(!mcp0.repoManifestTrusted)
        let manifest = try #require(mcp0.untrustedManifest)
        #expect(manifest.servers.map(\.name) == ["stitch"])

        #expect(f.controller.approveProjectMcpTrust(projectId: project.id, sha256Hex: manifest.sha256Hex))
        let mcp1 = try #require(f.controller.projectMcpStatus(projectId: project.id))
        #expect(mcp1.repoManifestTrusted)
        #expect(mcp1.activeServers.contains("stitch"))

        // Per-project override disables server cleanly.
        #expect(f.controller.setProjectMcpOverride(projectId: project.id, serverName: "stitch", enabled: false))
        let mcp2 = try #require(f.controller.projectMcpStatus(projectId: project.id))
        #expect(!mcp2.activeServers.contains("stitch"))

        // Revoke trust marks manifest untrusted again.
        #expect(f.controller.revokeProjectMcpTrust(projectId: project.id))
        let mcp3 = try #require(f.controller.projectMcpStatus(projectId: project.id))
        #expect(!mcp3.repoManifestTrusted)

        // Thread creation, mode/effort update, driver switch, PR link, and deletion.
        let thread = try #require(
            f.controller.createThread(
                projectId: project.id,
                title: "Build Sparks UI",
                worktreeMode: "in_place",
                interactionMode: "plan",
                reasoningEffort: "high"
            )
        )
        #expect(thread.effectiveMode == "plan")
        #expect(thread.effectiveEffort == "high")

        #expect(
            f.controller.updateThread(
                threadId: thread.id,
                interactionMode: "default",
                reasoningEffort: "xhigh"
            )
        )
        #expect(f.controller.switchDriver(threadId: thread.id, driver: "codex_cli", model: "gpt-5.4"))
        #expect(
            f.controller.linkPullRequest(
                threadId: thread.id,
                url: "https://github.com/emresimseeek/flash-launcher/pull/99"
            )
        )

        let detail = try #require(f.controller.threadDetail(threadId: thread.id))
        #expect(detail.thread.effectiveMode == "default")
        #expect(detail.thread.effectiveEffort == "xhigh")
        #expect(detail.thread.driver == "codex_cli")
        #expect(detail.thread.linkedPrUrl == "https://github.com/emresimseeek/flash-launcher/pull/99")

        // Automations CRUD (never allows full_access).
        #expect(
            f.controller.saveAutomation(
                projectId: project.id,
                name: "Nightly Audit",
                prompt: "Review recent commits",
                driver: "native",
                everySecs: 3600,
                approvalPolicy: "read_only"
            )
        )
        let auto = try #require(f.controller.automations.first)
        #expect(f.controller.toggleAutomation(id: auto.id, enabled: false))
        #expect(f.controller.deleteAutomation(id: auto.id))
        #expect(f.controller.deleteThread(threadId: thread.id, force: true))
    }

    @Test("standalone Sparks window consumes Esc and never closes on cancel")
    func standaloneWindowNeverClosesOnEscape() throws {
        let f = try SparksCoreFixture("sparks-window")
        let registry = HostedWindows()
        let winCtrl = SparksWindowController(
            controller: f.controller,
            activator: SparksTestActivator(),
            scheduler: ManualScheduler(),
            probe: nil,
            registry: registry
        )
        winCtrl.orderFront = { _ in }
        let model = winCtrl.show()
        #expect(winCtrl.isOpen)
        #expect(model.sidebarTab == .threads)

        // Pressing Esc calls `cancelOperation` on the HostedWindow; Sparks MUST stay open!
        let hostedWin = try #require(winCtrl.window)
        hostedWin.cancelOperation(nil)
        #expect(winCtrl.isOpen)

        winCtrl.close()
        #expect(!winCtrl.isOpen)
    }
}
