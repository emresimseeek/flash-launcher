import AppKit
import Foundation
import Observation

/// Pending masked secret prompt surfaced inside the active thread timeline.
public struct SparksPendingSecretPrompt: Equatable, Identifiable, Sendable {
    public let runId: String
    public let requestId: String
    public let label: String
    public let reason: String
    public let delivery: String
    public let envKey: String?

    public var id: String { "\(runId):\(requestId)" }
}

/// Interactive view-model for the standalone macOS Flash Sparks desktop window.
@MainActor
@Observable
public final class SparksWorkspaceModel {
    @ObservationIgnored public let controller: SparksController
    @ObservationIgnored public var onOpenSettings: (@MainActor () -> Void)?
    @ObservationIgnored private var lastObservedRunStatuses: [String: String] = [:]
    @ObservationIgnored private var activeTerminalHandle: SparksTerminalHandle?
    @ObservationIgnored private var activeTerminalTimeoutTask: Task<Void, Never>?
    @ObservationIgnored private var sasPollTask: Task<Void, Never>?
    @ObservationIgnored private var remoteDiffTask: Task<Void, Never>?

    public var sidebarTab: SparksSidebarTab = .threads
    public var rightTab: SparksRightTab = .changes
    public var inboxFilter: SparksInboxFilter = .all
    public var isInspectorVisible = true
    public var selectedEnvironmentId = "local"
    public var selectedProjectId: String?
    public var selectedThreadId: String?
    public var threadDetail: SparksThreadDetail?
    public var childThreads: [SparksChildThread] = []
    public var diffSummary: SparksDiffSummary?
    public var selectedDiffPath: String?
    public var selectedDiffPatch: SparksDiffFilePatch?
    public var projectMcpStatus: SparksProjectMcpStatus?
    public var skills: [SparksSkillSummary] = []

    // Remote environments & pairing state
    public var showingMachinesSheet = false
    public var showingHandoffSheet = false
    public var hostStatus: SparksHostStatus?
    public var tailscaleStatus: SparksTailscaleStatus?
    public var remoteCapabilitiesByEnv: [String: SparksEnvCapabilities] = [:]
    public var remoteProjectsByEnv: [String: [SparksRemoteProjectSummary]] = [:]
    public var pingResultsByEnv: [String: SparksPingResult] = [:]
    public var activeSasPair: SparksPairBeginResult?
    public var generatedFlashLink: SparksFlashLinkResult?
    public var pairingWindowExpiresAtMs: Int64?
    public var isRemoteBusy = false
    public var remoteNotice: String?

    // Composer & inline dialogs
    public var composerText = ""
    public var secretDrafts: [String: String] = [:]
    public var commitMessage = ""
    public var showingCreatePrSheet = false
    public var prTitleDraft = ""
    public var prBodyDraft = ""
    public var prDraftToggle = false
    public var showingMultiReviewSheet = false
    public var showingNewAutomationSheet = false
    public var terminalCommand = ""
    public var terminalOutput = ""
    public var isRunningTerminalCommand = false

    public init(controller: SparksController) {
        self.controller = controller
    }

    deinit {
        activeTerminalTimeoutTask?.cancel()
        activeTerminalHandle?.cancel()
        sasPollTask?.cancel()
        remoteDiffTask?.cancel()
    }

    public func secretDraft(for promptId: String) -> String {
        secretDrafts[promptId] ?? ""
    }

    public func setSecretDraft(_ value: String, for promptId: String) {
        if value.isEmpty {
            secretDrafts.removeValue(forKey: promptId)
        } else {
            secretDrafts[promptId] = value
        }
    }

    public var activeThread: SparksThread? {
        threadDetail?.thread ?? controller.inbox.first { $0.id == selectedThreadId }
    }

    public var activeProject: SparksProject? {
        if let pid = selectedProjectId ?? activeThread?.projectId {
            return controller.projects.first { $0.id == pid }
        }
        return controller.projects.first
    }

    public var activeWorktreeDirectory: String? {
        if activeThread?.isRemote == true { return nil }
        return activeThread?.worktreePath ?? activeProject?.rootPath
    }

    public var selectedEnvironmentLabel: String {
        controller.environmentLabel(for: selectedEnvironmentId)
    }

    public func selectEnvironment(_ envId: String) {
        if envId != "local", controller.environment(for: envId) == nil {
            selectedEnvironmentId = "local"
            return
        }
        selectedEnvironmentId = envId
        if envId != "local" {
            loadRemoteMetadata(for: envId)
        }
    }

    public func refreshHostStatus() {
        hostStatus = controller.envHostStatus()
    }

    public func toggleHostDaemon() {
        if controller.remoteHostRunning {
            hostStatus = controller.envHostStop()
            generatedFlashLink = nil
            pairingWindowExpiresAtMs = nil
            remoteNotice = "Stopped local remote host daemon"
        } else {
            hostStatus = controller.envHostStart()
            remoteNotice = hostStatus?.running == true ? "Started loopback remote host daemon" : nil
        }
    }

    public func probeTailscale() {
        isRemoteBusy = true
        remoteNotice = nil
        Task { @MainActor [weak self] in
            guard let self else { return }
            self.tailscaleStatus = await self.controller.envTailscaleProbeAsync()
            self.isRemoteBusy = false
        }
    }

    public func enableTailscaleServe() {
        isRemoteBusy = true
        remoteNotice = nil
        Task { @MainActor [weak self] in
            guard let self else { return }
            if let info = await self.controller.envTailscaleServeEnableAsync() {
                self.remoteNotice = "Tailscale Serve active at \(info.httpsUrl)"
            }
            self.hostStatus = self.controller.envHostStatus()
            self.isRemoteBusy = false
        }
    }

    public func disableTailscaleServe() {
        isRemoteBusy = true
        remoteNotice = nil
        Task { @MainActor [weak self] in
            guard let self else { return }
            _ = await self.controller.envTailscaleServeDisableAsync()
            self.hostStatus = self.controller.envHostStatus()
            self.remoteNotice = "Disabled Tailscale Serve"
            self.isRemoteBusy = false
        }
    }

    public func openPairingWindow() {
        pairingWindowExpiresAtMs = controller.envPairWindowOpen()
        hostStatus = controller.envHostStatus()
        if pairingWindowExpiresAtMs != nil {
            remoteNotice = "Pairing window open for 120 seconds"
        }
    }

    public func generateOnePasteFlashLink(endpointUrl: String? = nil) {
        if let link = controller.envPairFlashLink(endpointUrl: endpointUrl) {
            generatedFlashLink = link
            hostStatus = controller.envHostStatus()
            remoteNotice = "Generated 5-minute single-use flash-link://"
        }
    }

    public func cancelSasPairing() {
        sasPollTask?.cancel()
        sasPollTask = nil
        activeSasPair = nil
    }

    public func startSasPairing(endpointUrl: String, label: String?) {
        let ep = endpointUrl.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !ep.isEmpty else { return }
        cancelSasPairing()
        isRemoteBusy = true
        remoteNotice = nil
        Task { @MainActor [weak self] in
            guard let self else { return }
            let started = await self.controller.envPairBeginAsync(endpointUrl: ep, label: label)
            self.isRemoteBusy = false
            guard let started else { return }
            self.activeSasPair = started
            self.startSasPolling(pairId: started.pairId)
        }
    }

    private func startSasPolling(pairId: String) {
        sasPollTask?.cancel()
        sasPollTask = Task { @MainActor [weak self] in
            for _ in 0..<SparksMetrics.maxSasPollAttempts {
                try? await Task.sleep(nanoseconds: SparksMetrics.sasPollIntervalNanoseconds)
                guard !Task.isCancelled, let self, self.activeSasPair?.pairId == pairId else { return }
                guard let poll = await self.controller.envPairPollAsync(pairId: pairId) else {
                    continue
                }
                if poll.state == "approved" {
                    self.activeSasPair = nil
                    self.remoteNotice = poll.environment.map { "Paired with \($0.label)" } ?? "Machine paired"
                    if let envId = poll.environment?.id {
                        self.loadRemoteMetadata(for: envId)
                    }
                    return
                }
                if poll.state == "rejected" || poll.state == "expired" {
                    self.activeSasPair = nil
                    self.remoteNotice = "Pairing \(poll.state)"
                    return
                }
            }
            if let self, self.activeSasPair?.pairId == pairId {
                self.activeSasPair = nil
                self.remoteNotice = "Pairing timed out"
            }
        }
    }

    public func pairWithFlashLink(uri: String, label: String?) {
        let trimmed = uri.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return }
        isRemoteBusy = true
        remoteNotice = nil
        Task { @MainActor [weak self] in
            guard let self else { return }
            if let env = await self.controller.envPairLinkAsync(flashLink: trimmed, label: label) {
                self.remoteNotice = "Linked \(env.label)"
                self.loadRemoteMetadata(for: env.id)
            }
            self.isRemoteBusy = false
        }
    }

    public func pingEnvironment(_ envId: String) {
        Task { @MainActor [weak self] in
            guard let self else { return }
            if let result = await self.controller.envPingAsync(environmentId: envId) {
                self.pingResultsByEnv[envId] = result
                if let caps = result.capabilities {
                    self.remoteCapabilitiesByEnv[envId] = caps
                }
            }
        }
    }

    public func loadRemoteMetadata(for envId: String) {
        guard envId != "local" else { return }
        Task { @MainActor [weak self] in
            guard let self else { return }
            if let caps = await self.controller.envCapabilitiesAsync(environmentId: envId) {
                self.remoteCapabilitiesByEnv[envId] = caps
            }
            let projects = await self.controller.envProjectsListAsync(environmentId: envId)
            if !projects.isEmpty || self.remoteProjectsByEnv[envId] == nil {
                self.remoteProjectsByEnv[envId] = projects
            }
        }
    }

    public func unlinkEnvironment(_ envId: String) {
        if controller.envUnlink(environmentId: envId) {
            if selectedEnvironmentId == envId {
                selectedEnvironmentId = "local"
            }
            remoteCapabilitiesByEnv.removeValue(forKey: envId)
            remoteProjectsByEnv.removeValue(forKey: envId)
            pingResultsByEnv.removeValue(forKey: envId)
            hostStatus = controller.envHostStatus()
            remoteNotice = "Unlinked and revoked machine"
        }
    }

    public func handoffActiveThread(
        to targetEnvId: String,
        remoteProjectId: String?,
        includePatch: Bool,
        prompt: String
    ) {
        guard let tid = selectedThreadId else { return }
        let trimmedPrompt = prompt.trimmingCharacters(in: .whitespacesAndNewlines)
        isRemoteBusy = true
        remoteNotice = nil
        Task { @MainActor [weak self] in
            guard let self else { return }
            let result = await self.controller.threadHandoffAsync(
                threadId: tid,
                targetEnvironmentId: targetEnvId,
                remoteProjectId: remoteProjectId,
                includePatch: includePatch,
                prompt: trimmedPrompt.isEmpty ? nil : trimmedPrompt
            )
            self.isRemoteBusy = false
            if let result {
                self.showingHandoffSheet = false
                self.selectThread(result.targetThread.id)
                self.loadRemoteMetadata(for: targetEnvId)
            }
        }
    }

    public var filteredRootThreads: [SparksThread] {
        controller.inbox.filter { thread in
            if thread.parentThreadId != nil { return false }
            if let pid = selectedProjectId, thread.projectId != pid { return false }
            var visited: Set<String> = []
            return matchesFilterOrDescendant(thread, visited: &visited)
        }
    }

    public func directChildren(of parentId: String) -> [SparksThread] {
        controller.inbox.filter { $0.parentThreadId == parentId }
    }

    public func visibleChildren(of parentId: String) -> [SparksThread] {
        let children = directChildren(of: parentId)
        if inboxFilter == .all { return children }
        let matching = children.filter { child in
            var visited: Set<String> = [parentId]
            return matchesFilterOrDescendant(child, visited: &visited)
        }
        return matching.isEmpty ? children : matching
    }

    private func matchesFilterOrDescendant(_ thread: SparksThread, visited: inout Set<String>) -> Bool {
        guard visited.insert(thread.id).inserted else { return false }
        if matchesFilter(thread) { return true }
        return directChildren(of: thread.id).contains { matchesFilterOrDescendant($0, visited: &visited) }
    }

    private func matchesFilter(_ thread: SparksThread) -> Bool {
        switch inboxFilter {
        case .all: return true
        case .running: return thread.status == "running"
        case .approval: return thread.status == "waiting_approval"
        case .unread: return thread.unread
        }
    }

    public var pendingSecretPrompts: [SparksPendingSecretPrompt] {
        guard let detail = threadDetail else { return [] }
        let activeRunIds = Set(controller.state?.activeRunIds ?? [])
        let activeRuns = detail.runs.filter { run in
            run.status == "running" || run.status == "waiting_approval" || activeRunIds.contains(run.id)
        }
        var order: [String] = []
        var requested: [String: SparksPendingSecretPrompt] = [:]
        var resolved: Set<String> = []
        for run in activeRuns {
            for ev in detail.mergedEvents(forRunId: run.id) {
                if ev.type == "secret_requested", let rid = ev.runId, let reqId = ev.requestId {
                    if requested[reqId] == nil { order.append(reqId) }
                    requested[reqId] = SparksPendingSecretPrompt(
                        runId: rid,
                        requestId: reqId,
                        label: ev.label ?? "Secret",
                        reason: ev.reason ?? "Required by active command",
                        delivery: ev.delivery ?? "env",
                        envKey: ev.envKey
                    )
                } else if ev.type == "secret_resolved", let reqId = ev.requestId {
                    resolved.insert(reqId)
                }
            }
        }
        return order.compactMap { reqId in
            guard !resolved.contains(reqId) else { return nil }
            return requested[reqId]
        }
    }

    public func reloadAll() {
        controller.refresh()
        controller.refreshDrivers()
        if selectedThreadId == nil {
            if let pid = selectedProjectId {
                selectedThreadId = controller.inbox.first { $0.projectId == pid }?.id
            } else {
                selectedThreadId = controller.inbox.first?.id
            }
        }
        if selectedProjectId == nil {
            selectedProjectId = activeThread?.projectId ?? controller.projects.first?.id
        }
        reloadSelectedThread()
        reloadProjectAux()
    }

    public func selectThread(_ threadId: String?) {
        let previousProjectId = selectedProjectId
        selectedThreadId = threadId
        diffSummary = nil
        selectedDiffPath = nil
        selectedDiffPatch = nil
        secretDrafts.removeAll()
        lastObservedRunStatuses.removeAll()
        if let tid = threadId, let thread = controller.inbox.first(where: { $0.id == tid }) {
            selectedProjectId = thread.projectId
            if thread.unread {
                _ = controller.updateThread(threadId: tid, unread: false)
            }
        }
        reloadSelectedThread()
        if selectedProjectId != previousProjectId {
            reloadProjectAux()
        }
    }

    public func selectProject(_ projectId: String?) {
        selectedProjectId = projectId
        reloadProjectAux()
    }

    public func reloadSelectedThread(includeDiff: Bool? = nil) {
        guard let tid = selectedThreadId else {
            remoteDiffTask?.cancel()
            threadDetail = nil
            childThreads = []
            diffSummary = nil
            selectedDiffPath = nil
            selectedDiffPatch = nil
            lastObservedRunStatuses.removeAll()
            return
        }
        let isRemote =
            controller.inbox.first(where: { $0.id == tid })?.isRemote
            ?? threadDetail?.thread.isRemote
            ?? false
        let wantsDiff = includeDiff ?? (isInspectorVisible && rightTab == .changes)
        // Never block @MainActor fetching remote diffs synchronously; load cached thread state
        // immediately and dispatch remote diff fetches asynchronously.
        let syncDiff = wantsDiff && !isRemote
        let detail = controller.threadDetail(threadId: tid, includeDiff: syncDiff)
        threadDetail = detail

        if let envId = detail?.thread.effectiveEnvironmentId, envId != "local",
            remoteCapabilitiesByEnv[envId] == nil
        {
            loadRemoteMetadata(for: envId)
        }

        let transitionedToTerminal = recordRunStatusTransitions(detail?.runs ?? [])
        if syncDiff {
            applyDiffSummary(detail?.diff, threadId: tid)
        } else if (wantsDiff && isRemote) || (transitionedToTerminal && isInspectorVisible && rightTab == .changes) {
            refreshDiff()
        }
        childThreads = controller.childThreads(parentThreadId: tid)
    }

    private func recordRunStatusTransitions(_ runs: [SparksRun]) -> Bool {
        var sawTerminalTransition = false
        var updated: [String: String] = [:]
        for run in runs {
            updated[run.id] = run.status
            if let prev = lastObservedRunStatuses[run.id],
                Self.isActiveRunStatus(prev),
                !Self.isActiveRunStatus(run.status)
            {
                sawTerminalTransition = true
            }
        }
        lastObservedRunStatuses = updated
        return sawTerminalTransition
    }

    private static func isActiveRunStatus(_ status: String) -> Bool {
        status == "running" || status == "waiting_approval"
    }

    private func applyDiffSummary(_ summary: SparksDiffSummary?, threadId: String) {
        diffSummary = summary
        let availablePaths = Set(summary?.files.map(\.path) ?? [])
        if let path = selectedDiffPath, availablePaths.contains(path) {
            selectedDiffPatch = controller.diffFile(threadId: threadId, path: path)
        } else if let first = summary?.files.first?.path {
            selectedDiffPath = first
            selectedDiffPatch = controller.diffFile(threadId: threadId, path: first)
        } else {
            selectedDiffPath = nil
            selectedDiffPatch = nil
        }
    }

    public func reloadProjectAux() {
        guard let pid = activeProject?.id else {
            projectMcpStatus = nil
            skills = []
            return
        }
        projectMcpStatus = controller.projectMcpStatus(projectId: pid)
        skills = controller.listSkills(projectId: pid)
    }

    public func pickAndAddProject() {
        let panel = NSOpenPanel()
        panel.canChooseDirectories = true
        panel.canChooseFiles = false
        panel.allowsMultipleSelection = false
        panel.prompt = "Add Workspace"
        panel.message = "Select a local git repository or project folder for Flash Sparks."
        guard panel.runModal() == .OK, let url = panel.url else { return }
        if let proj = controller.addProject(rootPath: url.path(percentEncoded: false)) {
            selectedProjectId = proj.id
            reloadProjectAux()
        }
    }

    public func createNewThread() {
        guard let pid = activeProject?.id else {
            pickAndAddProject()
            return
        }
        let targetEnv = selectedEnvironmentId
        if targetEnv != "local" {
            let linkedRemotePid = controller.linkedRemoteProjectId(localProjectId: pid, environmentId: targetEnv)
            isRemoteBusy = true
            Task { @MainActor [weak self] in
                guard let self else { return }
                let created = await self.controller.createThreadAsync(
                    projectId: pid,
                    environmentId: targetEnv,
                    remoteProjectId: linkedRemotePid
                )
                self.isRemoteBusy = false
                if let created {
                    self.sidebarTab = .threads
                    self.selectThread(created.id)
                }
            }
            return
        }
        if let created = controller.createThread(projectId: pid) {
            sidebarTab = .threads
            selectThread(created.id)
        }
    }

    public func sendPrompt() {
        let text = composerText.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !text.isEmpty else { return }
        if selectedThreadId == nil {
            if selectedEnvironmentId != "local" {
                guard let pid = activeProject?.id else {
                    pickAndAddProject()
                    return
                }
                let targetEnv = selectedEnvironmentId
                let linkedRemotePid = controller.linkedRemoteProjectId(localProjectId: pid, environmentId: targetEnv)
                composerText = ""
                isRemoteBusy = true
                Task { @MainActor [weak self] in
                    guard let self else { return }
                    if let created = await self.controller.createThreadAsync(
                        projectId: pid,
                        environmentId: targetEnv,
                        remoteProjectId: linkedRemotePid
                    ) {
                        self.sidebarTab = .threads
                        self.selectThread(created.id)
                        _ = await self.controller.startRunAsync(threadId: created.id, prompt: text)
                        self.reloadSelectedThread(includeDiff: false)
                    }
                    self.isRemoteBusy = false
                }
                return
            }
            createNewThread()
        }
        guard let tid = selectedThreadId else { return }
        if text.hasPrefix("/review") {
            composerText = ""
            showingMultiReviewSheet = true
            return
        }
        if activeThread?.isRemote == true {
            composerText = ""
            Task { @MainActor [weak self] in
                guard let self else { return }
                _ = await self.controller.startRunAsync(threadId: tid, prompt: text)
                self.reloadSelectedThread(includeDiff: false)
            }
            return
        }
        if controller.startRun(threadId: tid, prompt: text) != nil {
            composerText = ""
            reloadSelectedThread(includeDiff: false)
        }
    }

    public func selectDiffFile(_ path: String) {
        guard let tid = selectedThreadId else { return }
        selectedDiffPath = path
        if activeThread?.isRemote == true {
            remoteDiffTask?.cancel()
            remoteDiffTask = Task { @MainActor [weak self] in
                guard let self else { return }
                let patch = await self.controller.diffFileAsync(threadId: tid, path: path)
                guard !Task.isCancelled, self.selectedThreadId == tid, self.selectedDiffPath == path else { return }
                self.selectedDiffPatch = patch
            }
            return
        }
        selectedDiffPatch = controller.diffFile(threadId: tid, path: path)
    }

    public func refreshDiff() {
        guard let tid = selectedThreadId else { return }
        if activeThread?.isRemote == true {
            remoteDiffTask?.cancel()
            remoteDiffTask = Task { @MainActor [weak self] in
                guard let self else { return }
                let summary = await self.controller.diffSummaryAsync(threadId: tid)
                guard !Task.isCancelled, self.selectedThreadId == tid else { return }
                self.diffSummary = summary
                let availablePaths = Set(summary?.files.map(\.path) ?? [])
                let targetPath: String?
                if let current = self.selectedDiffPath, availablePaths.contains(current) {
                    targetPath = current
                } else {
                    targetPath = summary?.files.first?.path
                }
                self.selectedDiffPath = targetPath
                if let targetPath {
                    let patch = await self.controller.diffFileAsync(threadId: tid, path: targetPath)
                    guard !Task.isCancelled, self.selectedThreadId == tid, self.selectedDiffPath == targetPath else {
                        return
                    }
                    self.selectedDiffPatch = patch
                } else {
                    self.selectedDiffPatch = nil
                }
            }
            return
        }
        applyDiffSummary(controller.diffSummary(threadId: tid), threadId: tid)
    }

    public func decideApproval(_ approval: SparksApproval, decision: String) {
        if activeThread?.isRemote == true {
            Task { @MainActor [weak self] in
                guard let self else { return }
                _ = await self.controller.decideApprovalAsync(approvalId: approval.id, decision: decision)
                self.reloadSelectedThread(includeDiff: false)
            }
            return
        }
        _ = controller.decideApproval(approvalId: approval.id, decision: decision)
        reloadSelectedThread(includeDiff: false)
    }

    public func cancelActiveRun(threadId: String) {
        if activeThread?.isRemote == true {
            Task { @MainActor [weak self] in
                guard let self else { return }
                _ = await self.controller.cancelRunAsync(threadId: threadId)
                self.reloadSelectedThread(includeDiff: false)
            }
            return
        }
        _ = controller.cancelRun(threadId: threadId)
        reloadSelectedThread(includeDiff: false)
    }

    public func submitSecretPrompt(_ prompt: SparksPendingSecretPrompt) {
        let val = secretDraft(for: prompt.id)
        guard !val.isEmpty else { return }
        secretDrafts.removeValue(forKey: prompt.id)
        if activeThread?.isRemote == true {
            Task { @MainActor [weak self] in
                guard let self else { return }
                _ = await self.controller.submitSecretAsync(
                    runId: prompt.runId, requestId: prompt.requestId, value: val)
                self.reloadSelectedThread(includeDiff: false)
            }
            return
        }
        _ = controller.submitSecret(runId: prompt.runId, requestId: prompt.requestId, value: val)
        reloadSelectedThread(includeDiff: false)
    }

    public func denySecretPrompt(_ prompt: SparksPendingSecretPrompt) {
        secretDrafts.removeValue(forKey: prompt.id)
        if activeThread?.isRemote == true {
            Task { @MainActor [weak self] in
                guard let self else { return }
                _ = await self.controller.denySecretAsync(runId: prompt.runId, requestId: prompt.requestId)
                self.reloadSelectedThread(includeDiff: false)
            }
            return
        }
        _ = controller.denySecret(runId: prompt.runId, requestId: prompt.requestId)
        reloadSelectedThread(includeDiff: false)
    }

    public func commitActiveWorktree(threadId: String) {
        let msg = commitMessage.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !msg.isEmpty else { return }
        if activeThread?.isRemote == true {
            commitMessage = ""
            Task { @MainActor [weak self] in
                guard let self else { return }
                if await self.controller.commitWorktreeAsync(threadId: threadId, message: msg) {
                    self.refreshDiff()
                }
            }
            return
        }
        if controller.commitWorktree(threadId: threadId, message: msg) {
            commitMessage = ""
            refreshDiff()
        }
    }

    public func discardActiveWorktree(threadId: String) {
        if activeThread?.isRemote == true {
            Task { @MainActor [weak self] in
                guard let self else { return }
                _ = await self.controller.discardWorktreeAsync(threadId: threadId)
                self.refreshDiff()
            }
            return
        }
        _ = controller.discardWorktree(threadId: threadId)
        refreshDiff()
    }

    /// Cancels any active on-demand worktree terminal command and terminates its child process.
    public func cancelTerminalCommand() {
        activeTerminalTimeoutTask?.cancel()
        activeTerminalTimeoutTask = nil
        if let handle = activeTerminalHandle {
            handle.cancel()
            activeTerminalHandle = nil
        }
        if isRunningTerminalCommand {
            isRunningTerminalCommand = false
            terminalOutput += "[command cancelled]\n"
        }
    }

    /// Runs one explicit user-triggered shell command inside the active worktree directory
    /// (lazy on-demand terminal tab — spawns zero processes until the user executes a command).
    public func runTerminalCommand() {
        let cmd = terminalCommand.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !cmd.isEmpty, let cwd = activeWorktreeDirectory, !isRunningTerminalCommand else { return }
        terminalCommand = ""
        isRunningTerminalCommand = true
        terminalOutput += "$ \(cmd)\n"

        let handle = SparksTerminalHandle()
        activeTerminalHandle = handle
        let timeoutNanos = SparksMetrics.terminalTimeoutNanoseconds
        activeTerminalTimeoutTask?.cancel()
        activeTerminalTimeoutTask = Task {
            try? await Task.sleep(nanoseconds: timeoutNanos)
            guard !Task.isCancelled else { return }
            handle.cancel(timedOut: true)
        }

        SparksTerminalRunner.run(
            command: cmd,
            cwd: cwd,
            maxBytes: SparksMetrics.terminalOutputMaxBytes,
            chunkBytes: SparksMetrics.terminalReadChunkBytes,
            handle: handle
        ) { [weak self] output in
            Task { @MainActor [weak self] in
                guard let self, self.activeTerminalHandle === handle else { return }
                self.activeTerminalTimeoutTask?.cancel()
                self.activeTerminalTimeoutTask = nil
                self.activeTerminalHandle = nil
                self.terminalOutput += output
                if !output.isEmpty, !output.hasSuffix("\n") { self.terminalOutput += "\n" }
                self.isRunningTerminalCommand = false
            }
        }
    }
}

/// Owns the real standalone macOS **Flash Sparks** desktop window (`NSWindow`).
///
/// Key invariants:
/// - Appears in Dock, `⌘Tab`, Mission Control, and Fullscreen (`showsInDock: true`,
///   `window.level = .normal`, `collectionBehavior = [.fullScreenPrimary]`).
/// - **NEVER closes on `Esc` or focus loss** (`hosted.onCancel = { true }`).
/// - Closing the window destroys only UI state; active agent runs and worktrees keep running
///   uninterrupted inside Rust core and surface live status in the Menu Bar & opt-in HUD pill.
@MainActor
public final class SparksWindowController {
    private let hosted: HostedWindowController
    private let controller: SparksController

    public private(set) var model: SparksWorkspaceModel?
    public var isOpen: Bool { hosted.isOpen }
    public var window: NSWindow? { hosted.window }
    public var onOpenSettings: (@MainActor () -> Void)?

    public var orderFront: @MainActor (NSWindow) -> Void {
        get { hosted.orderFront }
        set { hosted.orderFront = newValue }
    }

    public init(
        controller: SparksController,
        activator: AppActivator,
        scheduler: Scheduler,
        probe: TimingProbe?,
        registry: HostedWindows
    ) {
        self.controller = controller
        self.hosted = HostedWindowController(
            spec: HostedWindowSpec(
                title: "Flash Sparks",
                identifier: "flash.sparks.workspace",
                size: NSSize(width: SparksMetrics.windowWidth, height: SparksMetrics.windowHeight),
                autosaveName: "FlashSparksWorkspaceWindow",
                minSize: NSSize(width: SparksMetrics.windowMinWidth, height: SparksMetrics.windowMinHeight),
                unifiedToolbar: true,
                cornerRadius: SettingsSidebarMetrics.windowCornerRadius,
                contentIgnoresSafeArea: true,
                showsInDock: true
            ),
            activator: activator,
            scheduler: scheduler,
            probe: probe,
            registry: registry
        )
        // Consume Esc so the standalone Sparks coding environment NEVER dismisses accidentally.
        hosted.onCancel = { true }
        hosted.onClose = { [weak self] in
            self?.model?.cancelTerminalCommand()
            self?.model?.cancelSasPairing()
            self?.model = nil
        }
    }

    @discardableResult
    public func show(tab: SparksSidebarTab? = nil, threadId: String? = nil) -> SparksWorkspaceModel {
        let active: SparksWorkspaceModel
        if let model {
            active = model
        } else {
            active = SparksWorkspaceModel(controller: controller)
            active.onOpenSettings = { [weak self] in self?.onOpenSettings?() }
            model = active
        }
        controller.ensureLoaded()
        active.reloadAll()
        if let tab { active.sidebarTab = tab }
        if let threadId { active.selectThread(threadId) }
        hosted.show(SparksWindowView(model: active), model: active)
        if let window = hosted.window {
            window.level = .normal
            window.collectionBehavior = [.fullScreenPrimary]
        }
        return active
    }

    public func coreChanged() {
        model?.reloadSelectedThread(includeDiff: false)
    }

    public func close() {
        model?.cancelTerminalCommand()
        model?.cancelSasPairing()
        hosted.close()
        model = nil
    }
}
