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

/// Thread-safe handle for cancelling and bounding an on-demand worktree terminal command.
private final class TerminalProcessHandle: @unchecked Sendable {
    private let lock = NSLock()
    private var process: Process?
    private var cancelled = false
    private var timedOut = false

    func attach(_ process: Process) -> Bool {
        lock.lock()
        defer { lock.unlock() }
        if cancelled {
            if process.isRunning { process.terminate() }
            return false
        }
        self.process = process
        return true
    }

    func cancel(timedOut: Bool = false) {
        let target: Process?
        lock.lock()
        cancelled = true
        if timedOut { self.timedOut = true }
        target = process
        process = nil
        lock.unlock()
        if let target, target.isRunning {
            target.terminate()
        }
    }

    var wasCancelled: Bool {
        lock.lock()
        defer { lock.unlock() }
        return cancelled
    }

    var wasTimedOut: Bool {
        lock.lock()
        defer { lock.unlock() }
        return timedOut
    }

    func clear() {
        lock.lock()
        process = nil
        lock.unlock()
    }
}

/// Interactive view-model for the standalone macOS Flash Sparks desktop window.
@MainActor
@Observable
public final class SparksWorkspaceModel {
    @ObservationIgnored public let controller: SparksController
    @ObservationIgnored public var onOpenSettings: (@MainActor () -> Void)?
    @ObservationIgnored private var lastObservedRunStatuses: [String: String] = [:]
    @ObservationIgnored private var activeTerminalHandle: TerminalProcessHandle?
    @ObservationIgnored private var activeTerminalTimeoutTask: Task<Void, Never>?

    public var sidebarTab: SparksSidebarTab = .threads
    public var rightTab: SparksRightTab = .changes
    public var inboxFilter: SparksInboxFilter = .all
    public var isInspectorVisible = true
    public var selectedProjectId: String?
    public var selectedThreadId: String?
    public var threadDetail: SparksThreadDetail?
    public var childThreads: [SparksChildThread] = []
    public var diffSummary: SparksDiffSummary?
    public var selectedDiffPath: String?
    public var selectedDiffPatch: SparksDiffFilePatch?
    public var projectMcpStatus: SparksProjectMcpStatus?
    public var skills: [SparksSkillSummary] = []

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
        activeThread?.worktreePath ?? activeProject?.rootPath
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
        if selectedProjectId == nil {
            selectedProjectId = controller.projects.first?.id
        }
        if selectedThreadId == nil {
            selectedThreadId = controller.inbox.first?.id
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
            threadDetail = nil
            childThreads = []
            diffSummary = nil
            selectedDiffPath = nil
            selectedDiffPatch = nil
            lastObservedRunStatuses.removeAll()
            return
        }
        let wantsDiff = includeDiff ?? (isInspectorVisible && rightTab == .changes)
        let detail = controller.threadDetail(threadId: tid, includeDiff: wantsDiff)
        threadDetail = detail

        let transitionedToTerminal = recordRunStatusTransitions(detail?.runs ?? [])
        if wantsDiff {
            applyDiffSummary(detail?.diff, threadId: tid)
        } else if transitionedToTerminal, isInspectorVisible, rightTab == .changes {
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
        if let created = controller.createThread(projectId: pid) {
            sidebarTab = .threads
            selectThread(created.id)
        }
    }

    public func sendPrompt() {
        let text = composerText.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !text.isEmpty else { return }
        if selectedThreadId == nil {
            createNewThread()
        }
        guard let tid = selectedThreadId else { return }
        if text.hasPrefix("/review") {
            composerText = ""
            showingMultiReviewSheet = true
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
        selectedDiffPatch = controller.diffFile(threadId: tid, path: path)
    }

    public func refreshDiff() {
        guard let tid = selectedThreadId else { return }
        applyDiffSummary(controller.diffSummary(threadId: tid), threadId: tid)
    }

    public func submitSecretPrompt(_ prompt: SparksPendingSecretPrompt) {
        let val = secretDraft(for: prompt.id)
        guard !val.isEmpty else { return }
        secretDrafts.removeValue(forKey: prompt.id)
        _ = controller.submitSecret(runId: prompt.runId, requestId: prompt.requestId, value: val)
        reloadSelectedThread(includeDiff: false)
    }

    public func denySecretPrompt(_ prompt: SparksPendingSecretPrompt) {
        secretDrafts.removeValue(forKey: prompt.id)
        _ = controller.denySecret(runId: prompt.runId, requestId: prompt.requestId)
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

        let handle = TerminalProcessHandle()
        activeTerminalHandle = handle
        let timeoutNanos = SparksMetrics.terminalTimeoutNanoseconds
        activeTerminalTimeoutTask?.cancel()
        activeTerminalTimeoutTask = Task {
            try? await Task.sleep(nanoseconds: timeoutNanos)
            guard !Task.isCancelled else { return }
            handle.cancel(timedOut: true)
        }

        Task.detached(priority: .userInitiated) { [weak self, handle] in
            let maxBytes = SparksMetrics.terminalOutputMaxBytes
            let chunkBytes = SparksMetrics.terminalReadChunkBytes
            let process = Process()
            process.executableURL = URL(fileURLWithPath: "/bin/zsh")
            process.arguments = ["-lc", cmd]
            process.currentDirectoryURL = URL(fileURLWithPath: cwd)
            process.standardInput = FileHandle.nullDevice
            let pipe = Pipe()
            process.standardOutput = pipe
            process.standardError = pipe

            var output = ""
            do {
                try process.run()
                try? pipe.fileHandleForWriting.close()
                guard handle.attach(process) else {
                    process.waitUntilExit()
                    try? pipe.fileHandleForReading.close()
                    return
                }
                var buffer = Data()
                var truncated = false
                let reader = pipe.fileHandleForReading
                while true {
                    guard let chunk = try? reader.read(upToCount: chunkBytes), !chunk.isEmpty else {
                        break
                    }
                    if buffer.count < maxBytes {
                        let remaining = maxBytes - buffer.count
                        if chunk.count <= remaining {
                            buffer.append(chunk)
                        } else {
                            buffer.append(chunk.prefix(remaining))
                            truncated = true
                        }
                    } else {
                        truncated = true
                    }
                }
                try? reader.close()
                process.waitUntilExit()
                handle.clear()
                output = String(decoding: buffer, as: UTF8.self)
                if truncated {
                    output += "\n[output truncated at 64 KiB]\n"
                }
                if handle.wasTimedOut {
                    output += "\n[command timed out]\n"
                }
            } catch {
                handle.clear()
                try? pipe.fileHandleForWriting.close()
                try? pipe.fileHandleForReading.close()
                output = "[failed to launch command]\n"
            }

            await MainActor.run { [weak self] in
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
        hosted.close()
        model = nil
    }
}
