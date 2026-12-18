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
    @ObservationIgnored var sasPollTask: Task<Void, Never>?
    @ObservationIgnored private var remoteDiffTask: Task<Void, Never>?
    @ObservationIgnored private var remoteDetailTask: Task<Void, Never>?
    @ObservationIgnored var loadingMetadataEnvs: Set<String> = []
    @ObservationIgnored var metadataAttemptedEnvs: Set<String> = []
    @ObservationIgnored var syncingSessionsEnvs: Set<String> = []
    private var remoteBusyCount = 0

    public var sidebarTab: SparksSidebarTab = .threads
    public var rightTab: SparksRightTab = .changes
    public var inboxFilter: SparksInboxFilter = .all
    public var searchQuery = ""
    public var collapsedEnvironmentIds: Set<String> = []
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
    public var remoteNotice: String?

    public var isRemoteBusy: Bool { remoteBusyCount > 0 }

    func beginRemoteBusy() { remoteBusyCount += 1 }
    func endRemoteBusy() { remoteBusyCount = max(0, remoteBusyCount - 1) }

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
        remoteDetailTask?.cancel()
    }

    public func cancelRemoteTasks() {
        remoteDiffTask?.cancel()
        remoteDetailTask?.cancel()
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
        if let pid = selectedProjectId,
            let proj = controller.localProjects.first(where: { $0.id == pid })
        {
            return proj
        }
        if let tid = activeThread?.projectId,
            let proj = controller.localProjects.first(where: { $0.id == tid })
        {
            return proj
        }
        return controller.localProjects.first
    }

    public var activeWorktreeDirectory: String? {
        if activeThread?.isRemote == true { return nil }
        guard let dir = activeThread?.worktreePath ?? activeProject?.rootPath, !dir.isEmpty else {
            return nil
        }
        return dir
    }

    public var filteredRootThreads: [SparksThread] {
        controller.inbox.filter { thread in
            if thread.parentThreadId != nil { return false }
            if !thread.isRemote, let pid = selectedProjectId, thread.projectId != pid { return false }
            var visited: Set<String> = []
            return matchesFilterOrDescendant(thread, visited: &visited)
        }
    }

    public func filteredRootThreads(forEnvironment envId: String) -> [SparksThread] {
        filteredRootThreads.filter { $0.effectiveEnvironmentId == envId }
    }

    public func toggleEnvironmentCollapsed(_ envId: String) {
        if collapsedEnvironmentIds.contains(envId) {
            collapsedEnvironmentIds.remove(envId)
        } else {
            collapsedEnvironmentIds.insert(envId)
        }
    }

    public func projectName(for projectId: String) -> String? {
        controller.projects.first { $0.id == projectId }?.name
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
        let q = searchQuery.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
        if !q.isEmpty {
            let envName = controller.environmentLabel(for: thread.effectiveEnvironmentId).lowercased()
            let projName = (projectName(for: thread.projectId) ?? "").lowercased()
            let branch = (thread.branchName ?? "").lowercased()
            let hit =
                thread.title.lowercased().contains(q)
                || envName.contains(q)
                || projName.contains(q)
                || branch.contains(q)
            if !hit { return false }
        }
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
        if selectedProjectId == nil && controller.outboundEnvironments.isEmpty {
            selectedProjectId = activeThread?.projectId ?? controller.localProjects.first?.id
        }
        reloadSelectedThread(hydrateRemote: true)
        reloadProjectAux()
        for env in controller.outboundEnvironments {
            if !metadataAttemptedEnvs.contains(env.id) {
                loadRemoteMetadata(for: env.id)
            }
        }
    }

    public func selectThread(_ threadId: String?) {
        let previousEffectiveProjectId = activeProject?.id
        selectedThreadId = threadId
        diffSummary = nil
        selectedDiffPath = nil
        selectedDiffPatch = nil
        secretDrafts.removeAll()
        lastObservedRunStatuses.removeAll()
        if let tid = threadId, let thread = controller.inbox.first(where: { $0.id == tid }) {
            // Preserve "All Workspaces" unified multi-machine sidebar view when paired peers exist,
            // and never replace a local project filter with a virtual remote project id.
            if !thread.isRemote && (selectedProjectId != nil || controller.outboundEnvironments.isEmpty) {
                selectedProjectId = thread.projectId
            }
            if thread.unread {
                _ = controller.updateThread(threadId: tid, unread: false)
            }
        }
        reloadSelectedThread(hydrateRemote: true)
        let currentEffectiveProjectId = activeProject?.id
        if currentEffectiveProjectId != previousEffectiveProjectId
            || projectMcpStatus?.projectId != currentEffectiveProjectId
        {
            reloadProjectAux()
        }
    }

    public func selectProject(_ projectId: String?) {
        selectedProjectId = projectId
        reloadProjectAux()
    }

    public func reloadSelectedThread(includeDiff: Bool? = nil, hydrateRemote: Bool = false) {
        guard let tid = selectedThreadId else {
            remoteDiffTask?.cancel()
            remoteDetailTask?.cancel()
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
        // Never block @MainActor fetching remote diffs/history synchronously; load cached thread
        // state immediately and preserve any already-hydrated remote history across local ticks.
        let syncDiff = wantsDiff && !isRemote
        let freshLocal = controller.threadDetail(threadId: tid, includeDiff: syncDiff)
        let detail = isRemote ? freshLocal?.mergingHydratedHistory(from: threadDetail) : freshLocal
        threadDetail = detail

        if let envId = detail?.thread.effectiveEnvironmentId, envId != "local",
            remoteCapabilitiesByEnv[envId] == nil,
            !metadataAttemptedEnvs.contains(envId)
        {
            loadRemoteMetadata(for: envId)
        }

        let transitionedToTerminal = recordRunStatusTransitions(detail?.runs ?? [])
        let wantsTerminalDiff = transitionedToTerminal && isInspectorVisible && rightTab == .changes
        if syncDiff {
            applyDiffSummary(detail?.diff, threadId: tid)
        } else if isRemote && (hydrateRemote || transitionedToTerminal) {
            hydrateRemoteThreadDetail(threadId: tid, includeDiff: wantsDiff || wantsTerminalDiff)
        } else if (wantsDiff && isRemote) || wantsTerminalDiff {
            refreshDiff()
        }
        childThreads = controller.childThreads(parentThreadId: tid)
    }

    private func hydrateRemoteThreadDetail(threadId: String, includeDiff: Bool) {
        remoteDetailTask?.cancel()
        if includeDiff {
            remoteDiffTask?.cancel()
        }
        remoteDetailTask = Task { @MainActor [weak self] in
            guard let self else { return }
            let hydrated = await self.controller.threadDetailAsync(
                threadId: threadId, includeDiff: includeDiff, syncRemote: true, suppressError: true)
            guard !Task.isCancelled, self.selectedThreadId == threadId, let hydrated else { return }
            self.threadDetail = hydrated
            _ = self.recordRunStatusTransitions(hydrated.runs)
            if includeDiff {
                self.diffSummary = hydrated.diff
                let availablePaths = Set(hydrated.diff?.files.map(\.path) ?? [])
                let targetPath: String?
                if let current = self.selectedDiffPath, availablePaths.contains(current) {
                    targetPath = current
                } else {
                    targetPath = hydrated.diff?.files.first?.path
                    self.selectedDiffPath = targetPath
                }
                if let path = targetPath {
                    let patch = await self.controller.diffFileAsync(threadId: threadId, path: path)
                    if !Task.isCancelled, self.selectedThreadId == threadId, self.selectedDiffPath == path {
                        self.selectedDiffPatch = patch
                    }
                } else {
                    self.selectedDiffPatch = nil
                }
            }
        }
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
        guard let project = activeProject, project.isLocalWorkspace else {
            projectMcpStatus = nil
            skills = []
            return
        }
        projectMcpStatus = controller.projectMcpStatus(projectId: project.id)
        skills = controller.listSkills(projectId: project.id)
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
            guard !isRemoteBusy else { return }
            let linkedRemotePid = controller.linkedRemoteProjectId(localProjectId: pid, environmentId: targetEnv)
            beginRemoteBusy()
            Task { @MainActor [weak self] in
                guard let self else { return }
                let created = await self.controller.createThreadAsync(
                    projectId: pid,
                    environmentId: targetEnv,
                    remoteProjectId: linkedRemotePid
                )
                self.endRemoteBusy()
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
        if text.hasPrefix("/review") {
            if selectedThreadId != nil {
                composerText = ""
                showingMultiReviewSheet = true
            }
            return
        }
        if selectedThreadId == nil {
            if selectedEnvironmentId != "local" {
                guard !isRemoteBusy else { return }
                guard let pid = activeProject?.id else {
                    pickAndAddProject()
                    return
                }
                let targetEnv = selectedEnvironmentId
                let linkedRemotePid = controller.linkedRemoteProjectId(localProjectId: pid, environmentId: targetEnv)
                composerText = ""
                beginRemoteBusy()
                Task { @MainActor [weak self] in
                    guard let self else { return }
                    var sent = false
                    if let created = await self.controller.createThreadAsync(
                        projectId: pid,
                        environmentId: targetEnv,
                        remoteProjectId: linkedRemotePid
                    ) {
                        self.sidebarTab = .threads
                        self.selectThread(created.id)
                        sent = await self.controller.startRunAsync(threadId: created.id, prompt: text) != nil
                        self.reloadSelectedThread(includeDiff: false)
                    }
                    if !sent, self.composerText.isEmpty {
                        self.composerText = text
                    }
                    self.endRemoteBusy()
                }
                return
            }
            createNewThread()
        }
        guard let tid = selectedThreadId else { return }
        if activeThread?.isRemote == true {
            guard !isRemoteBusy else { return }
            composerText = ""
            beginRemoteBusy()
            Task { @MainActor [weak self] in
                guard let self else { return }
                let run = await self.controller.startRunAsync(threadId: tid, prompt: text)
                if run == nil, self.composerText.isEmpty {
                    self.composerText = text
                }
                self.endRemoteBusy()
                if self.selectedThreadId == tid {
                    self.reloadSelectedThread(includeDiff: false)
                }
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
            guard !isRemoteBusy else { return }
            commitMessage = ""
            beginRemoteBusy()
            Task { @MainActor [weak self] in
                guard let self else { return }
                let ok = await self.controller.commitWorktreeAsync(threadId: threadId, message: msg)
                self.endRemoteBusy()
                if ok {
                    if self.selectedThreadId == threadId { self.refreshDiff() }
                } else if self.commitMessage.isEmpty {
                    self.commitMessage = msg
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
            beginRemoteBusy()
            Task { @MainActor [weak self] in
                guard let self else { return }
                _ = await self.controller.discardWorktreeAsync(threadId: threadId)
                self.endRemoteBusy()
                if self.selectedThreadId == threadId { self.refreshDiff() }
            }
            return
        }
        _ = controller.discardWorktree(threadId: threadId)
        refreshDiff()
    }

    public func refreshPullRequestStatus(threadId: String) {
        if activeThread?.isRemote == true {
            Task { @MainActor [weak self] in
                guard let self else { return }
                _ = await self.controller.refreshPullRequestStatusAsync(threadId: threadId)
                if self.selectedThreadId == threadId { self.reloadSelectedThread(includeDiff: false) }
            }
            return
        }
        _ = controller.refreshPullRequestStatus(threadId: threadId)
        reloadSelectedThread(includeDiff: false)
    }

    public func createPullRequest(
        threadId: String,
        title: String,
        body: String,
        draft: Bool,
        onSuccess: @escaping @MainActor () -> Void
    ) {
        if activeThread?.isRemote == true {
            beginRemoteBusy()
            Task { @MainActor [weak self] in
                guard let self else { return }
                let url = await self.controller.createPullRequestAsync(
                    threadId: threadId, title: title, body: body, draft: draft)
                self.endRemoteBusy()
                if url != nil {
                    if self.selectedThreadId == threadId { self.reloadSelectedThread(includeDiff: false) }
                    onSuccess()
                }
            }
            return
        }
        if controller.createPullRequest(threadId: threadId, title: title, body: body, draft: draft) != nil {
            reloadSelectedThread(includeDiff: false)
            onSuccess()
        }
    }

    public func cancelChildThread(_ childThreadId: String) {
        let isRemote =
            activeThread?.isRemote == true
            || controller.inbox.first(where: { $0.id == childThreadId })?.isRemote == true
        if isRemote {
            Task { @MainActor [weak self] in
                guard let self else { return }
                _ = await self.controller.cancelChildAsync(childThreadId: childThreadId)
                self.reloadSelectedThread(includeDiff: false)
            }
            return
        }
        _ = controller.cancelChild(childThreadId: childThreadId)
        reloadSelectedThread(includeDiff: false)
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
            self?.model?.generatedFlashLink = nil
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
        guard let model else { return }
        if let tid = model.selectedThreadId, !controller.inbox.contains(where: { $0.id == tid }) {
            model.selectThread(nil)
            return
        }
        model.reloadSelectedThread(includeDiff: false)
    }

    public func close() {
        model?.cancelTerminalCommand()
        model?.cancelSasPairing()
        model?.cancelRemoteTasks()
        model?.generatedFlashLink = nil
        hosted.close()
        model = nil
    }
}
