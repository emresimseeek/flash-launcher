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

    @Test("mergedEvents deduplicates persisted and live event overlaps without doubling deltas")
    func mergedEventsDeduplicatesOverlaps() throws {
        let e1 = SparksAgentEvent(type: "reasoning_delta", runId: "r1", delta: "step 1 ")
        let e2 = SparksAgentEvent(type: "reasoning_delta", runId: "r1", delta: "step 2")
        let e3 = SparksAgentEvent(type: "tool_call_started", runId: "r1", callId: "c1", toolName: "read_file")
        let e4 = SparksAgentEvent(
            type: "tool_call_completed", runId: "r1", callId: "c1", toolName: "read_file", ok: true)

        let thread = SparksThread(
            id: "t1",
            projectId: "p1",
            title: "Test",
            status: "running",
            driver: "native",
            model: "default",
            worktreeMode: "in_place",
            approvalPolicy: "ask_on_write",
            unread: false,
            pinned: false,
            archived: false,
            createdAtMs: 0,
            updatedAtMs: 0
        )

        // Identical overlap (persisted == live) -> zero duplicates.
        let same = SparksThreadDetail(
            thread: thread,
            project: nil,
            runs: [],
            approvals: [],
            eventsByRun: ["r1": [e1, e2, e3]],
            liveEvents: ["r1": [e1, e2, e3]],
            liveText: [:],
            diff: nil
        )
        #expect(same.mergedEvents(forRunId: "r1") == [e1, e2, e3])

        // Live slightly ahead of persisted -> appends only the new tail event.
        let ahead = SparksThreadDetail(
            thread: thread,
            project: nil,
            runs: [],
            approvals: [],
            eventsByRun: ["r1": [e1, e2, e3]],
            liveEvents: ["r1": [e2, e3, e4]],
            liveText: [:],
            diff: nil
        )
        #expect(ahead.mergedEvents(forRunId: "r1") == [e1, e2, e3, e4])

        // Persisted contains live as a subslice -> zero duplicates.
        let persistedAhead = SparksThreadDetail(
            thread: thread,
            project: nil,
            runs: [],
            approvals: [],
            eventsByRun: ["r1": [e1, e2, e3, e4]],
            liveEvents: ["r1": [e2, e3]],
            liveText: [:],
            diff: nil
        )
        #expect(persistedAhead.mergedEvents(forRunId: "r1") == [e1, e2, e3, e4])
    }

    @Test("pendingSecretPrompts filters out terminal runs, keeps order, and isolates drafts")
    func pendingSecretPromptsAndDraftIsolation() throws {
        let f = try SparksCoreFixture("sparks-secrets")
        let model = SparksWorkspaceModel(controller: f.controller)
        let thread = SparksThread(
            id: "t1",
            projectId: "p1",
            title: "Secrets",
            status: "running",
            driver: "native",
            model: "default",
            worktreeMode: "in_place",
            approvalPolicy: "ask_on_write",
            unread: false,
            pinned: false,
            archived: false,
            createdAtMs: 0,
            updatedAtMs: 0
        )
        let deadRun = SparksRun(
            id: "r-dead",
            threadId: "t1",
            driver: "native",
            model: "default",
            status: "failed",
            prompt: "old",
            inputTokens: 0,
            outputTokens: 0,
            startedAtMs: 1
        )
        let liveRun = SparksRun(
            id: "r-live",
            threadId: "t1",
            driver: "native",
            model: "default",
            status: "running",
            prompt: "current",
            inputTokens: 0,
            outputTokens: 0,
            startedAtMs: 2
        )
        model.threadDetail = SparksThreadDetail(
            thread: thread,
            project: nil,
            runs: [deadRun, liveRun],
            approvals: [],
            eventsByRun: [
                "r-dead": [
                    SparksAgentEvent(type: "secret_requested", runId: "r-dead", requestId: "req-stale", label: "Stale")
                ],
                "r-live": [
                    SparksAgentEvent(type: "secret_requested", runId: "r-live", requestId: "req-1", label: "First"),
                    SparksAgentEvent(type: "secret_requested", runId: "r-live", requestId: "req-2", label: "Second"),
                ],
            ],
            liveEvents: [:],
            liveText: [:],
            diff: nil
        )

        let prompts = model.pendingSecretPrompts
        #expect(prompts.map(\.requestId) == ["req-1", "req-2"])

        model.setSecretDraft("alpha", for: prompts[0].id)
        model.setSecretDraft("beta", for: prompts[1].id)
        #expect(model.secretDraft(for: prompts[0].id) == "alpha")
        #expect(model.secretDraft(for: prompts[1].id) == "beta")

        model.selectThread(nil)
        #expect(model.secretDrafts.isEmpty)
    }

    @Test("presence HUD tears down panel when idle or disabled")
    func presenceHudZeroIdleTeardown() {
        let hud = SparksPresenceHudController()
        let idle = SparksPresence(
            attention: "idle",
            runningCount: 0,
            pendingApprovalCount: 0,
            completedUnreadCount: 0,
            failedUnreadCount: 0,
            pillTitle: "Idle",
            pillSubtitle: ""
        )
        hud.update(presence: idle, enabled: true)
        #expect(!hud.isPanelCreated)
        hud.close()
        #expect(!hud.isPanelCreated)
    }

    @Test("switching threads across projects clears diff state and refreshes project MCP status")
    func threadSwitchRefreshesProjectAux() throws {
        let f = try SparksCoreFixture("sparks-switch")
        let tempRoot = FileManager.default.temporaryDirectory.appending(
            path: "flash-sparks-nongit-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: tempRoot, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: tempRoot) }

        let p1 = try #require(
            f.controller.addProject(rootPath: f.repoURL.path(percentEncoded: false), worktreeMode: "in_place")
        )
        let p2 = try #require(
            f.controller.addProject(rootPath: tempRoot.path(percentEncoded: false), worktreeMode: "in_place")
        )
        let t1 = try #require(f.controller.createThread(projectId: p1.id, title: "One", worktreeMode: "in_place"))
        let t2 = try #require(f.controller.createThread(projectId: p2.id, title: "Two", worktreeMode: "in_place"))

        let model = SparksWorkspaceModel(controller: f.controller)
        model.selectThread(t1.id)
        #expect(model.projectMcpStatus?.projectId == p1.id)
        #expect(model.projectMcpStatus?.untrustedManifest != nil)

        model.selectThread(t2.id)
        #expect(model.selectedProjectId == p2.id)
        #expect(model.projectMcpStatus?.projectId == p2.id)
        #expect(model.projectMcpStatus?.untrustedManifest == nil)
        #expect(model.diffSummary == nil)
        #expect(model.selectedDiffPath == nil)
    }

    @Test("inbox filters keep root threads visible when a delegated child thread matches")
    func inboxFilterMatchesChildThreads() throws {
        let f = try SparksCoreFixture("sparks-filter-children")
        let root = SparksThread(
            id: "root-1",
            projectId: "p1",
            title: "Parent",
            status: "idle",
            driver: "native",
            model: "default",
            worktreeMode: "in_place",
            approvalPolicy: "ask_on_write",
            unread: false,
            pinned: false,
            archived: false,
            createdAtMs: 1,
            updatedAtMs: 1
        )
        let child = SparksThread(
            id: "child-1",
            projectId: "p1",
            parentThreadId: "root-1",
            role: "Security",
            title: "Review Child",
            status: "running",
            driver: "native",
            model: "default",
            worktreeMode: "in_place",
            approvalPolicy: "read_only",
            unread: true,
            pinned: false,
            archived: false,
            createdAtMs: 2,
            updatedAtMs: 2
        )
        f.controller.ensureLoaded()
        if var state = f.controller.state {
            state.inbox = [root, child]
            f.controller.state = state
        }
        let model = SparksWorkspaceModel(controller: f.controller)
        model.inboxFilter = .running
        #expect(model.filteredRootThreads.map(\.id) == ["root-1"])
        #expect(model.visibleChildren(of: "root-1").map(\.id) == ["child-1"])

        model.inboxFilter = .unread
        #expect(model.filteredRootThreads.map(\.id) == ["root-1"])

        model.inboxFilter = .approval
        #expect(model.filteredRootThreads.isEmpty)
    }

    @Test("reloadAll aligns selectedProjectId with the most recent inbox thread")
    func reloadAllAlignsProjectWithTopThread() throws {
        let f = try SparksCoreFixture("sparks-reload-align")
        let repo2 = FileManager.default.temporaryDirectory.appending(path: "flash-sparks-second-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: repo2, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: repo2) }

        let firstProject = try #require(
            f.controller.addProject(rootPath: f.repoURL.path(percentEncoded: false), worktreeMode: "in_place")
        )
        let secondProject = try #require(
            f.controller.addProject(rootPath: repo2.path(percentEncoded: false), worktreeMode: "in_place")
        )
        _ = try #require(
            f.controller.createThread(projectId: firstProject.id, title: "First Workspace", worktreeMode: "in_place"))
        let secondThread = try #require(
            f.controller.createThread(projectId: secondProject.id, title: "Second Workspace", worktreeMode: "in_place"))
        #expect(f.controller.updateThread(threadId: secondThread.id, pinned: true))

        let model = SparksWorkspaceModel(controller: f.controller)
        model.reloadAll()
        #expect(model.selectedThreadId == secondThread.id)
        #expect(model.selectedProjectId == secondProject.id)
        #expect(model.projectMcpStatus?.projectId == secondProject.id)
    }

    @Test("SparksTerminalRunner kills entire child process group on cancel without hanging")
    nonisolated func terminalRunnerKillsChildProcessGroup() async throws {
        let handle = SparksTerminalHandle()
        let finished = expectationFlag()

        SparksTerminalRunner.run(
            command: "sleep 30; echo should_not_print",
            cwd: "/tmp",
            maxBytes: SparksMetrics.terminalOutputMaxBytes,
            chunkBytes: SparksMetrics.terminalReadChunkBytes,
            handle: handle
        ) { output in
            finished.complete(output)
        }

        try await Task.sleep(for: .milliseconds(150))
        let cancelStart = ContinuousClock.now
        handle.cancel()

        let output = await finished.wait()
        let elapsed = ContinuousClock.now - cancelStart
        #expect(elapsed < .seconds(3))
        #expect(!output.contains("should_not_print"))
    }

    @Test("all four Sparks launcher commands have valid SF Symbols and amber tone")
    func sparksCommandsHaveValidSymbolsAndTone() {
        let expected: [(key: String, symbol: String)] = [
            ("sparks.open", "bolt.square.fill"),
            ("sparks.new", "square.and.pencil"),
            ("sparks.automations", "clock.arrow.2.circlepath"),
            ("sparks.mcp", "server.rack"),
        ]
        for entry in expected {
            #expect(CommandSymbols.ownSymbol(forIconKey: entry.key) == entry.symbol)
            #expect(NSImage(systemSymbolName: entry.symbol, accessibilityDescription: nil) != nil)
            let row = ResultRow(title: entry.key, iconKey: entry.key, kind: ResultRow.commandKind)
            #expect(FlashIconTone.forResultRow(row) == .amber)
        }
        #expect(CommandSymbols.symbol(forIconKey: "sparks.future_command") == "bolt.square.fill")
    }

    @Test(
        "two-node loopback E2EE flash-link pairing, capabilities, project link, remote thread create, handoff, and unlink"
    )
    func remoteFlashLinkPairingAndHandoffLifecycle() async throws {
        let host = try SparksCoreFixture("sparks-remote-host")
        let client = try SparksCoreFixture("sparks-remote-client")
        defer {
            _ = host.controller.envHostStop()
        }

        host.controller.ensureLoaded()
        client.controller.ensureLoaded()

        let hostProj = try #require(
            host.controller.addProject(
                rootPath: host.repoURL.path(percentEncoded: false), name: "HostRepo", worktreeMode: "in_place")
        )
        let clientProj = try #require(
            client.controller.addProject(
                rootPath: client.repoURL.path(percentEncoded: false), name: "ClientRepo", worktreeMode: "in_place")
        )

        // 1. Host starts loopback daemon on an ephemeral port and generates a 5-min flash-link://.
        let hostStatus = try #require(host.controller.envHostStart(port: 0))
        #expect(hostStatus.running)
        #expect(host.controller.remoteHostRunning)
        let flashLink = try #require(host.controller.envPairFlashLink())
        #expect(flashLink.flashLink.hasPrefix("flash-link://pair/v1?"))

        // 2. Client pairs via one-paste flash-link:// off @MainActor.
        let pairedEnv = try #require(
            await client.controller.envPairLinkAsync(flashLink: flashLink.flashLink, label: "Windows Rig")
        )
        #expect(pairedEnv.label == "Windows Rig")
        #expect(client.controller.environments.contains { $0.id == pairedEnv.id })
        #expect(client.controller.environmentLabel(for: pairedEnv.id) == "Windows Rig")

        // 3. Ping, capabilities, and exposed project discovery over E2EE.
        let ping = try #require(await client.controller.envPingAsync(environmentId: pairedEnv.id))
        #expect(ping.ok)
        let caps = try #require(await client.controller.envCapabilitiesAsync(environmentId: pairedEnv.id))
        #expect(caps.protocolVersion == 1)
        #expect(!caps.drivers.isEmpty)

        let discovered = try #require(await client.controller.envProjectsListAsync(environmentId: pairedEnv.id))
        #expect(discovered.contains { $0.id == hostProj.id })

        // Host's recorded inbound client peer has empty endpointUrl and must not appear as outbound.
        host.controller.refresh()
        #expect(host.controller.outboundEnvironments.isEmpty)
        #expect(!host.controller.environments.isEmpty)

        // 4. Explicit local -> remote project link + direct remote thread creation.
        #expect(
            client.controller.projectLinkRemote(
                localProjectId: clientProj.id, environmentId: pairedEnv.id, remoteProjectId: hostProj.id)
        )
        #expect(
            client.controller.linkedRemoteProjectId(localProjectId: clientProj.id, environmentId: pairedEnv.id)
                == hostProj.id
        )

        let remoteThread = try #require(
            await client.controller.createThreadAsync(
                projectId: clientProj.id,
                title: "Build on Windows",
                environmentId: pairedEnv.id
            )
        )
        #expect(remoteThread.isRemote)
        #expect(remoteThread.effectiveEnvironmentId == pairedEnv.id)

        // Remote threads must disable local worktree terminal directory.
        let model = SparksWorkspaceModel(controller: client.controller)
        model.selectEnvironment(pairedEnv.id)
        #expect(model.selectedEnvironmentId == pairedEnv.id)
        model.selectThread(remoteThread.id)
        #expect(model.activeWorktreeDirectory == nil)

        // 5. Cross-machine thread handoff archives local source thread and creates remote proxy.
        let localThread = try #require(
            client.controller.createThread(
                projectId: clientProj.id, title: "Local To Remote", worktreeMode: "in_place")
        )
        let handoff = try #require(
            await client.controller.threadHandoffAsync(
                threadId: localThread.id,
                targetEnvironmentId: pairedEnv.id,
                includePatch: false
            )
        )
        #expect(handoff.targetThread.isRemote)
        #expect(handoff.sourceThread?.archived == true)
        #expect(handoff.targetEnvironmentLabel == "Windows Rig")

        // 6. Hiding host project via remote_exposed = false returns an explicit empty list `[]`.
        #expect(host.controller.updateProject(id: hostProj.id, remoteExposed: false))
        let afterHide = try #require(await client.controller.envProjectsListAsync(environmentId: pairedEnv.id))
        #expect(afterHide.isEmpty)

        // 7. Unlink immediately revokes peer and resets Environment Switcher to "local".
        #expect(await client.controller.envUnlinkAsync(environmentId: pairedEnv.id))
        model.selectEnvironment(pairedEnv.id)
        #expect(model.selectedEnvironmentId == "local")
        #expect(client.controller.environments.isEmpty)
    }

    @Test("two-node interactive Vaudenay visual SAS pairing matches 6-digit code and approves cleanly")
    func interactiveVisualSasPairing() async throws {
        let host = try SparksCoreFixture("sparks-sas-host")
        let client = try SparksCoreFixture("sparks-sas-client")
        defer {
            _ = host.controller.envHostStop()
        }

        host.controller.ensureLoaded()
        client.controller.ensureLoaded()

        let hostStatus = try #require(host.controller.envHostStart(port: 0))
        let endpoint = try #require(hostStatus.loopbackUrl)
        #expect(host.controller.envPairWindowOpen() != nil)

        let begun = try #require(
            await client.controller.envPairBeginAsync(endpointUrl: endpoint, label: "Mac Studio")
        )
        #expect(begun.sasCode.count == 7)  // XXX-XXX

        let updatedHost = try #require(host.controller.envHostStatus())
        let pending = try #require(updatedHost.pendingPairApprovals.first { $0.pairId == begun.pairId })
        #expect(pending.sasCode == begun.sasCode)

        #expect(host.controller.envPairApprove(pairId: begun.pairId))

        let polled = try #require(await client.controller.envPairPollAsync(pairId: begun.pairId))
        #expect(polled.state == "approved")
        #expect(polled.environment?.label == "Mac Studio")
        #expect(client.controller.environments.count == 1)

        #expect(client.controller.envUnlink(environmentId: try #require(polled.environment?.id)))
    }

    @Test("T3 Connect full session sync mirrors remote sessions, groups by machine, and hydrates remote detail")
    func t3ConnectSessionSyncAndMachineGrouping() async throws {
        let host = try SparksCoreFixture("sparks-t3c-host")
        let client = try SparksCoreFixture("sparks-t3c-client")
        defer {
            _ = host.controller.envHostStop()
        }

        host.controller.ensureLoaded()
        client.controller.ensureLoaded()

        let hostProj = try #require(
            host.controller.addProject(
                rootPath: host.repoURL.path(percentEncoded: false), name: "HostWorkspace", worktreeMode: "in_place")
        )
        let hostThread = try #require(
            host.controller.createThread(
                projectId: hostProj.id,
                title: "Existing Host Session",
                worktreeMode: "in_place",
                interactionMode: "plan",
                reasoningEffort: "high"
            )
        )

        let hostStatus = try #require(host.controller.envHostStart(port: 0))
        #expect(hostStatus.running)
        let flashLink = try #require(host.controller.envPairFlashLink())
        let pairedEnv = try #require(
            await client.controller.envPairLinkAsync(flashLink: flashLink.flashLink, label: "Windows Desktop")
        )

        // Default share_local_sessions is false -> capabilities report 0 shared threads and sync mirrors nothing.
        let capsBefore = try #require(await client.controller.envCapabilitiesAsync(environmentId: pairedEnv.id))
        #expect(!capsBefore.shareLocalSessions)
        #expect(capsBefore.sharedThreadCount == 0)
        let syncBefore = try #require(await client.controller.envSyncSessionsAsync(environmentId: pairedEnv.id))
        #expect(syncBefore.syncedThreads == 0)

        // Enable T3 Connect local session sharing on the host's inbound peer record.
        host.controller.refresh()
        let inboundPeer = try #require(host.controller.environments.first)
        #expect(await host.controller.envUpdateAsync(environmentId: inboundPeer.id, shareLocalSessions: true) != nil)
        #expect(host.controller.environments.first(where: { $0.id == inboundPeer.id })?.shareLocalSessions == true)

        let capsAfter = try #require(await client.controller.envCapabilitiesAsync(environmentId: pairedEnv.id))
        #expect(capsAfter.shareLocalSessions)
        #expect(capsAfter.exposedProjectCount == 1)
        #expect(capsAfter.sharedThreadCount == 1)

        // Client syncs remote sessions -> mirrors Host's existing thread into a virtual project.
        let syncAfter = try #require(await client.controller.envSyncSessionsAsync(environmentId: pairedEnv.id))
        #expect(syncAfter.syncedThreads == 1)

        client.controller.refresh()
        let model = SparksWorkspaceModel(controller: client.controller)
        let remoteThreads = model.filteredRootThreads(forEnvironment: pairedEnv.id)
        let mirrored = try #require(remoteThreads.first { $0.title == "Existing Host Session" })
        #expect(mirrored.isRemote)
        #expect(mirrored.remoteThreadId == hostThread.id)

        // Cross-machine search filters by thread title and project name.
        model.searchQuery = "HostWorkspace"
        #expect(model.filteredRootThreads(forEnvironment: pairedEnv.id).map(\.id) == [mirrored.id])
        model.searchQuery = "nonexistent-query"
        #expect(model.filteredRootThreads(forEnvironment: pairedEnv.id).isEmpty)
        model.searchQuery = ""

        // Filtering local workspaces must never hide mirrored remote sessions, and activeProject stays local-only.
        model.selectedProjectId = "proj_local_other"
        #expect(model.filteredRootThreads(forEnvironment: pairedEnv.id).map(\.id) == [mirrored.id])
        #expect(model.activeProject == nil)
        model.selectedProjectId = nil

        // Hydrated remote history survives subsequent local sync_remote=false refreshes.
        let hydratedRun = SparksRun(
            id: "run_remote_hist",
            threadId: mirrored.id,
            driver: "native",
            model: "default",
            status: "completed",
            prompt: "Remote prompt",
            inputTokens: 10,
            outputTokens: 20,
            startedAtMs: 100
        )
        let hydratedEvent = SparksAgentEvent(type: "text_delta", runId: "run_remote_hist", delta: "Remote answer")
        let hydratedDetail = SparksThreadDetail(
            thread: mirrored,
            project: nil,
            runs: [hydratedRun],
            approvals: [],
            eventsByRun: ["run_remote_hist": [hydratedEvent]],
            liveEvents: [:],
            liveText: [:],
            diff: nil
        )
        let localTickDetail = SparksThreadDetail(
            thread: mirrored,
            project: nil,
            runs: [],
            approvals: [],
            eventsByRun: [:],
            liveEvents: [:],
            liveText: [:],
            diff: nil
        )
        let merged = localTickDetail.mergingHydratedHistory(from: hydratedDetail)
        #expect(merged.runs.map(\.id) == ["run_remote_hist"])
        #expect(merged.eventsByRun["run_remote_hist"] == [hydratedEvent])

        // On-demand remote detail hydration succeeds off @MainActor.
        let detail = try #require(
            await client.controller.threadDetailAsync(threadId: mirrored.id, includeDiff: false, syncRemote: true)
        )
        #expect(detail.thread.id == mirrored.id)
        #expect(detail.thread.effectiveMode == "plan")

        // Remote-only thread creation without a local project link works using remoteProjectId + remoteProjectName.
        let createdRemote = try #require(
            await client.controller.createThreadAsync(
                projectId: nil,
                title: "Remote Only Task",
                environmentId: pairedEnv.id,
                remoteProjectId: hostProj.id,
                remoteProjectName: hostProj.name
            )
        )
        #expect(createdRemote.isRemote)
        #expect(createdRemote.effectiveEnvironmentId == pairedEnv.id)
        #expect(client.controller.localProjects.isEmpty)

        // Unlinking removes the peer and all mirrored remote sessions cleanly.
        #expect(await client.controller.envUnlinkAsync(environmentId: pairedEnv.id))
        #expect(client.controller.environments.isEmpty)
        #expect(client.controller.inbox.filter(\.isRemote).isEmpty)
    }
}

private final class TerminalWaiter: @unchecked Sendable {
    private let lock = NSLock()
    private var value: String?
    private var continuation: CheckedContinuation<String, Never>?

    func complete(_ output: String) {
        lock.lock()
        let cont = continuation
        continuation = nil
        value = output
        lock.unlock()
        cont?.resume(returning: output)
    }

    func wait() async -> String {
        await withCheckedContinuation { cont in
            lock.lock()
            if let existing = value {
                lock.unlock()
                cont.resume(returning: existing)
            } else {
                continuation = cont
                lock.unlock()
            }
        }
    }
}

private func expectationFlag() -> TerminalWaiter {
    TerminalWaiter()
}
