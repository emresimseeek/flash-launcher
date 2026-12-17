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
    public var secretDraft = ""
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
            return matchesFilter(thread)
        }
    }

    public func directChildren(of parentId: String) -> [SparksThread] {
        controller.inbox.filter { $0.parentThreadId == parentId }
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
        var requested: [String: SparksPendingSecretPrompt] = [:]
        var resolved: Set<String> = []
        let allEvents = detail.runs.flatMap { run in
            (detail.eventsByRun[run.id] ?? []) + (detail.liveEvents[run.id] ?? [])
        }
        for ev in allEvents {
            if ev.type == "secret_requested", let rid = ev.runId, let reqId = ev.requestId {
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
        return requested.values.filter { !resolved.contains($0.requestId) }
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
        selectedThreadId = threadId
        selectedDiffPath = nil
        selectedDiffPatch = nil
        if let tid = threadId, let thread = controller.inbox.first(where: { $0.id == tid }) {
            selectedProjectId = thread.projectId
            if thread.unread {
                _ = controller.updateThread(threadId: tid, unread: false)
            }
        }
        reloadSelectedThread()
    }

    public func selectProject(_ projectId: String?) {
        selectedProjectId = projectId
        reloadProjectAux()
    }

    public func reloadSelectedThread() {
        guard let tid = selectedThreadId else {
            threadDetail = nil
            childThreads = []
            diffSummary = nil
            return
        }
        let detail = controller.threadDetail(threadId: tid, includeDiff: isInspectorVisible && rightTab == .changes)
        threadDetail = detail
        if let diff = detail?.diff {
            diffSummary = diff
        }
        childThreads = controller.childThreads(parentThreadId: tid)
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
            reloadSelectedThread()
        }
    }

    public func selectDiffFile(_ path: String) {
        guard let tid = selectedThreadId else { return }
        selectedDiffPath = path
        selectedDiffPatch = controller.diffFile(threadId: tid, path: path)
    }

    public func refreshDiff() {
        guard let tid = selectedThreadId else { return }
        diffSummary = controller.diffSummary(threadId: tid)
        if let path = selectedDiffPath {
            selectedDiffPatch = controller.diffFile(threadId: tid, path: path)
        } else if let first = diffSummary?.files.first?.path {
            selectDiffFile(first)
        }
    }

    public func submitSecretPrompt(_ prompt: SparksPendingSecretPrompt) {
        let val = secretDraft
        guard !val.isEmpty else { return }
        secretDraft = ""
        _ = controller.submitSecret(runId: prompt.runId, requestId: prompt.requestId, value: val)
        reloadSelectedThread()
    }

    public func denySecretPrompt(_ prompt: SparksPendingSecretPrompt) {
        secretDraft = ""
        _ = controller.denySecret(runId: prompt.runId, requestId: prompt.requestId)
        reloadSelectedThread()
    }

    /// Runs one explicit user-triggered shell command inside the active worktree directory
    /// (lazy on-demand terminal tab — spawns zero processes until the user executes a command).
    public func runTerminalCommand() {
        let cmd = terminalCommand.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !cmd.isEmpty, let cwd = activeWorktreeDirectory, !isRunningTerminalCommand else { return }
        terminalCommand = ""
        isRunningTerminalCommand = true
        terminalOutput += "$ \(cmd)\n"

        Task.detached(priority: .userInitiated) {
            let process = Process()
            process.executableURL = URL(fileURLWithPath: "/bin/zsh")
            process.arguments = ["-lc", cmd]
            process.currentDirectoryURL = URL(fileURLWithPath: cwd)
            let pipe = Pipe()
            process.standardOutput = pipe
            process.standardError = pipe
            let output: String
            do {
                try process.run()
                let data = pipe.fileHandleForReading.readDataToEndOfFile()
                process.waitUntilExit()
                output = String(decoding: data.prefix(SparksMetrics.terminalOutputMaxBytes), as: UTF8.self)
            } catch {
                output = "[failed to launch command]\n"
            }
            await MainActor.run { [weak self] in
                guard let self else { return }
                self.terminalOutput += output
                if !output.hasSuffix("\n") { self.terminalOutput += "\n" }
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
        model?.reloadSelectedThread()
        model?.reloadProjectAux()
    }

    public func close() {
        hosted.close()
        model = nil
    }
}
