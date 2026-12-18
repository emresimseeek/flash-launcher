import SwiftUI

/// Right collapsible inspector drawer inside Flash Sparks:
/// - `Changes`: git worktree file list, token-backed unified diff viewer, Commit / Discard / Create PR.
/// - `Subagents`: delegated child thread status, summary excerpts, Cancel, and Multi-Model Review launcher.
/// - `Terminal`: lazy on-demand worktree command runner (spawns zero processes when idle).
struct SparksInspectorView: View {
    @Bindable var model: SparksWorkspaceModel
    private var isDark: Bool { FlashThemeStore.shared.isDarkTheme }

    var body: some View {
        VStack(spacing: 0) {
            tabBar
            Rectangle().fill(FlashStyle.strokeDivider).frame(height: SparksMetrics.dividerWidth)
            switch model.rightTab {
            case .changes:
                changesTab
            case .subagents:
                subagentsTab
            case .terminal:
                terminalTab
            }
        }
        .background(FlashStyle.bgSidebar)
    }

    private var tabBar: some View {
        HStack(spacing: SparksMetrics.spaceXS) {
            ForEach(SparksRightTab.allCases) { tab in
                let active = model.rightTab == tab
                Button {
                    model.rightTab = tab
                    if tab == .changes { model.refreshDiff() }
                } label: {
                    HStack(spacing: SparksMetrics.spaceXS) {
                        Image(systemName: tab.symbol)
                            .font(SparksMetrics.microFont)
                        Text(tab.rawValue)
                            .font(SparksMetrics.captionFont)
                    }
                    .foregroundStyle(active ? FlashStyle.accentText : FlashStyle.textSecondary)
                    .padding(.horizontal, SparksMetrics.spaceS)
                    .padding(.vertical, SparksMetrics.spaceXS)
                    .background(
                        RoundedRectangle(cornerRadius: SparksMetrics.controlRadius, style: .continuous)
                            .fill(SparksMetrics.rowFill(selected: active, dark: isDark))
                    )
                }
                .buttonStyle(StitchPlainButtonStyle())
            }
            Spacer(minLength: 0)
        }
        .padding(.horizontal, SparksMetrics.spaceS)
        .frame(height: SparksMetrics.toolbarHeight)
    }

    // MARK: Changes & Unified Diff Viewer

    private var changesTab: some View {
        VStack(spacing: 0) {
            HStack(spacing: SparksMetrics.spaceS) {
                if let diff = model.diffSummary {
                    Text("\(diff.files.count) file(s)")
                        .font(SparksMetrics.captionFont)
                        .foregroundStyle(FlashStyle.textSecondary)
                    Text("+\(diff.totalInsertions)")
                        .font(SparksMetrics.monoBadgeFont)
                        .foregroundStyle(SparksMetrics.diffAddedText(dark: isDark))
                    Text("-\(diff.totalDeletions)")
                        .font(SparksMetrics.monoBadgeFont)
                        .foregroundStyle(SparksMetrics.diffRemovedText(dark: isDark))
                } else {
                    Text("No diff loaded")
                        .font(SparksMetrics.captionFont)
                        .foregroundStyle(FlashStyle.textTertiary)
                }
                Spacer(minLength: 0)
                Button {
                    model.refreshDiff()
                } label: {
                    Image(systemName: "arrow.clockwise")
                        .font(SparksMetrics.captionFont)
                        .foregroundStyle(FlashStyle.textSecondary)
                }
                .buttonStyle(StitchPlainButtonStyle())
                .help("Refresh Diff")
            }
            .padding(.horizontal, SparksMetrics.spaceM)
            .padding(.vertical, SparksMetrics.spaceS)

            if let files = model.diffSummary?.files, !files.isEmpty {
                ScrollView {
                    LazyVStack(alignment: .leading, spacing: SparksMetrics.spaceTiny) {
                        ForEach(files) { file in
                            let selected = model.selectedDiffPath == file.path
                            Button {
                                model.selectDiffFile(file.path)
                            } label: {
                                HStack(spacing: SparksMetrics.spaceXS) {
                                    Text(file.status.prefix(1).uppercased())
                                        .font(SparksMetrics.monoBadgeFont)
                                        .foregroundStyle(FlashStyle.accentText)
                                    Text(file.path)
                                        .font(SparksMetrics.monoBadgeFont)
                                        .foregroundStyle(FlashStyle.textPrimary)
                                        .lineLimit(SparksMetrics.singleLine)
                                        .truncationMode(.middle)
                                    Spacer(minLength: 0)
                                    Text("+\(file.insertions)")
                                        .font(SparksMetrics.microFont)
                                        .foregroundStyle(SparksMetrics.diffAddedText(dark: isDark))
                                    Text("-\(file.deletions)")
                                        .font(SparksMetrics.microFont)
                                        .foregroundStyle(SparksMetrics.diffRemovedText(dark: isDark))
                                }
                                .padding(.horizontal, SparksMetrics.spaceS)
                                .padding(.vertical, SparksMetrics.spaceXS)
                                .background(
                                    RoundedRectangle(cornerRadius: SparksMetrics.badgeRadius, style: .continuous)
                                        .fill(SparksMetrics.rowFill(selected: selected, dark: isDark))
                                )
                            }
                            .buttonStyle(StitchPlainButtonStyle())
                        }
                    }
                    .padding(.horizontal, SparksMetrics.spaceS)
                }
                .frame(maxHeight: SparksMetrics.diffListMaxHeight)

                Divider().overlay(FlashStyle.strokeDivider)
            }

            // Unified Patch Viewer
            ScrollView([.vertical, .horizontal]) {
                if let patch = model.selectedDiffPatch {
                    LazyVStack(alignment: .leading, spacing: 0) {
                        let lines = patch.patch.split(separator: "\n", omittingEmptySubsequences: false)
                        ForEach(Array(lines.enumerated()), id: \.offset) { _, line in
                            diffLineView(String(line))
                        }
                    }
                    .padding(SparksMetrics.spaceS)
                } else {
                    Text("Select a changed file to inspect its unified diff.")
                        .font(SparksMetrics.captionFont)
                        .foregroundStyle(FlashStyle.textTertiary)
                        .padding(SparksMetrics.spaceM)
                }
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity)
            .background(SparksMetrics.codeWellFill(dark: isDark))

            // Worktree Commit / Discard Actions
            if let thread = model.activeThread {
                VStack(spacing: SparksMetrics.spaceXS) {
                    TextField("Commit message\u{2026}", text: $model.commitMessage)
                        .textFieldStyle(.roundedBorder)
                        .font(SparksMetrics.captionFont)
                    HStack(spacing: SparksMetrics.spaceS) {
                        Button("Discard", role: .destructive) {
                            model.discardActiveWorktree(threadId: thread.id)
                        }
                        Spacer(minLength: 0)
                        Button("Commit") {
                            model.commitActiveWorktree(threadId: thread.id)
                        }
                        .buttonStyle(.borderedProminent)
                        .disabled(model.commitMessage.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
                    }
                }
                .padding(SparksMetrics.spaceS)
                .overlay(alignment: .top) {
                    Rectangle().fill(FlashStyle.strokeDivider).frame(height: SparksMetrics.dividerWidth)
                }
            }
        }
    }

    private func diffLineView(_ line: String) -> some View {
        let bg: Color
        let fg: Color
        if line.hasPrefix("+") && !line.hasPrefix("+++") {
            bg = SparksMetrics.diffAddedBg(dark: isDark)
            fg = SparksMetrics.diffAddedText(dark: isDark)
        } else if line.hasPrefix("-") && !line.hasPrefix("---") {
            bg = SparksMetrics.diffRemovedBg(dark: isDark)
            fg = SparksMetrics.diffRemovedText(dark: isDark)
        } else if line.hasPrefix("@@") {
            bg = SparksMetrics.diffHunkBg(dark: isDark)
            fg = SparksMetrics.diffHunkText(dark: isDark)
        } else {
            bg = FlashStyle.clear
            fg = FlashStyle.textSecondary
        }
        return Text(line.isEmpty ? " " : line)
            .font(SparksMetrics.monoFont)
            .foregroundStyle(fg)
            .frame(maxWidth: .infinity, alignment: .leading)
            .padding(.horizontal, SparksMetrics.spaceXS)
            .background(bg)
    }

    // MARK: Subagents & Multi-Model Review

    private var subagentsTab: some View {
        VStack(spacing: 0) {
            HStack {
                Text("Delegated Subagents (\(model.childThreads.count))")
                    .font(SparksMetrics.captionFont)
                    .foregroundStyle(FlashStyle.textSecondary)
                Spacer(minLength: 0)
                Button("Multi-Review") { model.showingMultiReviewSheet = true }
                    .font(SparksMetrics.captionFont)
                    .disabled(model.activeThread == nil)
            }
            .padding(SparksMetrics.spaceM)

            ScrollView {
                LazyVStack(alignment: .leading, spacing: SparksMetrics.spaceS) {
                    if model.childThreads.isEmpty {
                        Text("No subagents spawned for this thread yet. Run /review or delegate a parallel task.")
                            .font(SparksMetrics.captionFont)
                            .foregroundStyle(FlashStyle.textTertiary)
                            .padding(SparksMetrics.spaceM)
                    } else {
                        ForEach(model.childThreads) { child in
                            VStack(alignment: .leading, spacing: SparksMetrics.spaceXS) {
                                HStack(spacing: SparksMetrics.spaceXS) {
                                    Text(child.role.isEmpty ? "Subagent" : child.role)
                                        .font(SparksMetrics.subtitleFont)
                                    Text(child.status)
                                        .font(SparksMetrics.microFont)
                                        .foregroundStyle(FlashStyle.accentText)
                                    Spacer(minLength: 0)
                                    Button("Open") { model.selectThread(child.id) }
                                        .font(SparksMetrics.captionFont)
                                    if child.status == "running" {
                                        Button("Stop") {
                                            _ = model.controller.cancelChild(childThreadId: child.id)
                                            model.reloadSelectedThread()
                                        }
                                        .font(SparksMetrics.captionFont)
                                    }
                                }
                                if !child.summaryExcerpt.isEmpty {
                                    Text(child.summaryExcerpt)
                                        .font(SparksMetrics.captionFont)
                                        .foregroundStyle(FlashStyle.textSecondary)
                                        .lineLimit(SparksMetrics.maxExcerptLines)
                                }
                            }
                            .padding(SparksMetrics.spaceS)
                            .background(
                                RoundedRectangle(cornerRadius: SparksMetrics.controlRadius, style: .continuous)
                                    .fill(SparksMetrics.cardFill(dark: isDark))
                            )
                        }
                    }
                }
                .padding(.horizontal, SparksMetrics.spaceS)
            }
        }
    }

    // MARK: Lazy Worktree Terminal

    private var terminalTab: some View {
        let isRemote = model.activeThread?.isRemote == true
        return VStack(spacing: 0) {
            HStack(spacing: SparksMetrics.spaceXS) {
                Image(systemName: isRemote ? "network" : "folder")
                    .font(SparksMetrics.microFont)
                    .foregroundStyle(FlashStyle.textTertiary)
                Text(
                    isRemote
                        ? "Remote thread on \(model.controller.environmentLabel(for: model.activeThread?.environmentId))"
                        : (model.activeWorktreeDirectory ?? "No active worktree")
                )
                .font(SparksMetrics.monoBadgeFont)
                .foregroundStyle(FlashStyle.textSecondary)
                .lineLimit(SparksMetrics.singleLine)
                .truncationMode(.head)
                Spacer(minLength: 0)
                if !model.terminalOutput.isEmpty {
                    Button("Clear") { model.terminalOutput = "" }
                        .font(SparksMetrics.microFont)
                }
            }
            .padding(SparksMetrics.spaceS)

            ScrollView {
                Text(
                    isRemote
                        ? "Local shell terminal is disabled for remote threads. Send instructions through the remote agent or switch to a local thread."
                        : (model.terminalOutput.isEmpty
                            ? "Run a command inside this worktree\u{2026}" : model.terminalOutput)
                )
                .font(SparksMetrics.monoFont)
                .foregroundStyle(
                    isRemote || model.terminalOutput.isEmpty ? FlashStyle.textTertiary : FlashStyle.textPrimary
                )
                .textSelection(.enabled)
                .frame(maxWidth: .infinity, alignment: .leading)
                .padding(SparksMetrics.spaceS)
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity)
            .background(SparksMetrics.codeWellFill(dark: isDark))

            HStack(spacing: SparksMetrics.spaceXS) {
                TextField("Command (e.g. git status)\u{2026}", text: $model.terminalCommand)
                    .textFieldStyle(.roundedBorder)
                    .font(SparksMetrics.monoFont)
                    .disabled(isRemote)
                    .onSubmit { model.runTerminalCommand() }
                if model.isRunningTerminalCommand {
                    Button("Stop", role: .destructive) { model.cancelTerminalCommand() }
                } else {
                    Button("Run") { model.runTerminalCommand() }
                        .buttonStyle(.borderedProminent)
                        .disabled(isRemote || model.activeWorktreeDirectory == nil)
                }
            }
            .padding(SparksMetrics.spaceS)
        }
    }
}
