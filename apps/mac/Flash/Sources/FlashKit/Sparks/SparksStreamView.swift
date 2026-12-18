import SwiftUI

/// Center thread workspace: driver/mode/effort/policy/PR toolbar, live streaming event timeline,
/// inline Approval & Secret Cards, Repo `.mcp.json` trust banner, and floating prompt composer.
struct SparksStreamView: View {
    @Bindable var model: SparksWorkspaceModel
    private var isDark: Bool { FlashThemeStore.shared.isDarkTheme }

    var body: some View {
        VStack(spacing: 0) {
            toolbar
            Rectangle().fill(FlashStyle.strokeDivider).frame(height: SparksMetrics.dividerWidth)
            if let thread = model.activeThread {
                timeline(for: thread)
                composerBar(for: thread)
            } else {
                emptyState
            }
        }
    }

    // MARK: Toolbar

    private var toolbar: some View {
        HStack(spacing: SparksMetrics.spaceS) {
            if let thread = model.activeThread {
                if thread.isRemote {
                    pillBadge(
                        icon: "network",
                        text: model.controller.environmentLabel(for: thread.environmentId),
                        tint: FlashStyle.accentText
                    )
                }

                if let branch = thread.branchName, !branch.isEmpty {
                    pillBadge(icon: "arrow.triangle.branch", text: branch, tint: FlashStyle.accentText)
                }

                // Mid-thread Driver Switcher
                Menu {
                    ForEach(driverChoices(for: thread), id: \.0) { id, label in
                        Button(label) {
                            Task { @MainActor in
                                _ = await model.controller.switchDriverAsync(threadId: thread.id, driver: id)
                                model.reloadSelectedThread(includeDiff: false)
                            }
                        }
                    }
                } label: {
                    pillBadge(icon: "cpu", text: driverLabel(thread.driver), tint: FlashStyle.textSecondary)
                }
                .menuStyle(.borderlessButton)

                // Interaction Mode (Default vs Plan)
                Button {
                    let next = thread.effectiveMode == "plan" ? "default" : "plan"
                    Task { @MainActor in
                        _ = await model.controller.updateThreadAsync(threadId: thread.id, interactionMode: next)
                        model.reloadSelectedThread(includeDiff: false)
                    }
                } label: {
                    pillBadge(
                        icon: thread.effectiveMode == "plan" ? "eye.fill" : "bolt.fill",
                        text: thread.effectiveMode == "plan" ? "Plan" : "Default",
                        tint: thread.effectiveMode == "plan" ? FlashStyle.statusWarning : FlashStyle.accentText
                    )
                }
                .buttonStyle(StitchPlainButtonStyle())
                .help("Toggle hard read-only Plan mode vs Default execution")

                // Reasoning Effort Selector
                Menu {
                    ForEach(["low", "medium", "high", "xhigh"], id: \.self) { effort in
                        Button(effort.uppercased()) {
                            Task { @MainActor in
                                _ = await model.controller.updateThreadAsync(
                                    threadId: thread.id, reasoningEffort: effort)
                                model.reloadSelectedThread(includeDiff: false)
                            }
                        }
                    }
                } label: {
                    pillBadge(
                        icon: "brain",
                        text: thread.effectiveEffort.uppercased(),
                        tint: FlashStyle.textSecondary
                    )
                }
                .menuStyle(.borderlessButton)

                // Approval Policy Selector
                Menu {
                    ForEach(policyChoices, id: \.0) { id, label in
                        Button(label) {
                            Task { @MainActor in
                                _ = await model.controller.updateThreadAsync(threadId: thread.id, approvalPolicy: id)
                                model.reloadSelectedThread(includeDiff: false)
                            }
                        }
                    }
                } label: {
                    pillBadge(
                        icon: "shield.lefthalf.filled",
                        text: policyLabel(thread.approvalPolicy),
                        tint: FlashStyle.textSecondary
                    )
                }
                .menuStyle(.borderlessButton)

                Spacer(minLength: 0)

                // Linked PR status pill or Create PR button
                if let prUrl = thread.linkedPrUrl, !prUrl.isEmpty {
                    let snap = thread.parsedPrSnapshot
                    Button {
                        model.refreshPullRequestStatus(threadId: thread.id)
                    } label: {
                        pillBadge(
                            icon: "arrow.triangle.pull",
                            text: snap.map { "PR \u{00B7} \($0.checksState)" } ?? "Linked PR",
                            tint: prTint(snap?.checksState)
                        )
                    }
                    .buttonStyle(StitchPlainButtonStyle())
                    .help("Refresh GitHub PR status")
                } else {
                    Button {
                        model.prTitleDraft = thread.title
                        model.showingCreatePrSheet = true
                    } label: {
                        pillBadge(icon: "arrow.triangle.pull", text: "Create PR", tint: FlashStyle.textSecondary)
                    }
                    .buttonStyle(StitchPlainButtonStyle())
                }

                if !thread.isRemote && !model.controller.outboundEnvironments.isEmpty {
                    Button {
                        model.showingHandoffSheet = true
                    } label: {
                        pillBadge(icon: "arrow.right.circle", text: "Hand Off", tint: FlashStyle.accentText)
                    }
                    .buttonStyle(StitchPlainButtonStyle())
                    .help("Hand off this thread to a paired remote machine")
                }

                Button {
                    model.showingMultiReviewSheet = true
                } label: {
                    pillBadge(icon: "checkmark.seal", text: "/review", tint: FlashStyle.accentText)
                }
                .buttonStyle(StitchPlainButtonStyle())
                .help("Launch Parallel Multi-Model Review")

                Button {
                    model.isInspectorVisible.toggle()
                    if model.isInspectorVisible { model.refreshDiff() }
                } label: {
                    Image(systemName: "sidebar.right")
                        .font(SparksMetrics.subtitleFont)
                        .foregroundStyle(model.isInspectorVisible ? FlashStyle.accentText : FlashStyle.textSecondary)
                        .frame(width: SparksMetrics.iconButtonSize, height: SparksMetrics.iconButtonSize)
                }
                .buttonStyle(StitchPlainButtonStyle())
                .help("Toggle Inspector Drawer")
            } else {
                Text("Select or create a Flash Sparks thread")
                    .font(SparksMetrics.subtitleFont)
                    .foregroundStyle(FlashStyle.textSecondary)
                Spacer(minLength: 0)
            }
        }
        .padding(.horizontal, SparksMetrics.spaceL)
        .frame(height: SparksMetrics.toolbarHeight)
    }

    // MARK: Timeline

    private func timeline(for thread: SparksThread) -> some View {
        ScrollView {
            LazyVStack(alignment: .leading, spacing: SparksMetrics.spaceM) {
                if let mcpStatus = model.projectMcpStatus,
                    mcpStatus.projectId == thread.projectId,
                    let untrusted = mcpStatus.untrustedManifest
                {
                    repoMcpTrustBanner(projectId: mcpStatus.projectId, manifest: untrusted)
                }

                if let detail = model.threadDetail {
                    ForEach(detail.runs) { run in
                        runBlock(run: run, detail: detail)
                    }

                    let pendingApprovals = detail.approvals.filter(\.isPending)
                    ForEach(pendingApprovals) { approval in
                        approvalCard(approval, thread: thread)
                    }
                }

                ForEach(model.pendingSecretPrompts) { secretPrompt in
                    secretCard(secretPrompt, thread: thread)
                }

                if let err = model.controller.errorText, !err.isEmpty {
                    Text(err)
                        .font(SparksMetrics.captionFont)
                        .foregroundStyle(FlashStyle.statusDanger)
                        .padding(SparksMetrics.spaceS)
                        .background(
                            RoundedRectangle(cornerRadius: SparksMetrics.controlRadius, style: .continuous)
                                .fill(SparksMetrics.badgeFill(FlashStyle.statusDanger))
                        )
                }
            }
            .padding(SparksMetrics.spaceL)
        }
    }

    private func runBlock(run: SparksRun, detail: SparksThreadDetail) -> some View {
        let events = detail.mergedEvents(forRunId: run.id)
        let reasoning = events.filter { $0.type == "reasoning_delta" }.compactMap(\.delta).joined()
        let tools = events.filter { $0.type == "tool_call_started" || $0.type == "tool_call_completed" }
        let children = events.filter { $0.type == "child_spawned" || $0.type == "child_completed" }
        let replyText =
            detail.liveText[run.id]
            ?? events.filter { $0.type == "text_delta" }.compactMap(\.delta).joined()

        return VStack(alignment: .leading, spacing: SparksMetrics.spaceS) {
            // User prompt turn card
            HStack(alignment: .top, spacing: SparksMetrics.spaceS) {
                Image(systemName: "person.circle.fill")
                    .font(SparksMetrics.titleFont)
                    .foregroundStyle(FlashStyle.accentText)
                VStack(alignment: .leading, spacing: SparksMetrics.spaceTiny) {
                    Text(run.prompt)
                        .font(SparksMetrics.bodyFont)
                        .foregroundStyle(FlashStyle.textPrimary)
                        .textSelection(.enabled)
                    Text("\(driverLabel(run.driver)) \u{00B7} \(run.status)")
                        .font(SparksMetrics.microFont)
                        .foregroundStyle(FlashStyle.textTertiary)
                }
                Spacer(minLength: 0)
            }
            .padding(SparksMetrics.spaceM)
            .background(
                RoundedRectangle(cornerRadius: SparksMetrics.cardRadius, style: .continuous)
                    .fill(SparksMetrics.cardFill(dark: isDark))
            )
            .overlay(
                RoundedRectangle(cornerRadius: SparksMetrics.cardRadius, style: .continuous)
                    .strokeBorder(SparksMetrics.cardBorder(dark: isDark), lineWidth: SparksMetrics.dividerWidth)
            )

            // Collapsible reasoning disclosure
            if !reasoning.isEmpty {
                DisclosureGroup("Reasoning") {
                    Text(reasoning)
                        .font(SparksMetrics.monoFont)
                        .foregroundStyle(FlashStyle.textSecondary)
                        .textSelection(.enabled)
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .padding(.top, SparksMetrics.spaceXS)
                }
                .font(SparksMetrics.captionFont)
                .foregroundStyle(FlashStyle.textSecondary)
                .padding(SparksMetrics.spaceS)
                .background(
                    RoundedRectangle(cornerRadius: SparksMetrics.controlRadius, style: .continuous)
                        .fill(SparksMetrics.codeWellFill(dark: isDark))
                )
            }

            // Structured tool call cards
            ForEach(Array(tools.enumerated()), id: \.offset) { _, ev in
                HStack(spacing: SparksMetrics.spaceS) {
                    Image(
                        systemName: ev.type == "tool_call_completed"
                            ? "checkmark.circle.fill" : "wrench.and.screwdriver"
                    )
                    .font(SparksMetrics.captionFont)
                    .foregroundStyle(ev.ok == false ? FlashStyle.statusDanger : FlashStyle.accentText)
                    Text(ev.toolName ?? "tool")
                        .font(SparksMetrics.monoBadgeFont)
                        .foregroundStyle(FlashStyle.textPrimary)
                    if let summary = ev.summary ?? ev.outputSummary, !summary.isEmpty {
                        Text(summary)
                            .font(SparksMetrics.captionFont)
                            .foregroundStyle(FlashStyle.textSecondary)
                            .lineLimit(SparksMetrics.singleLine)
                    }
                    Spacer(minLength: 0)
                }
                .padding(.horizontal, SparksMetrics.spaceS)
                .padding(.vertical, SparksMetrics.spaceXS)
                .background(
                    RoundedRectangle(cornerRadius: SparksMetrics.controlRadius, style: .continuous)
                        .fill(SparksMetrics.cardFill(dark: isDark))
                )
            }

            // Subagent delegation cards
            ForEach(Array(children.enumerated()), id: \.offset) { _, ev in
                HStack(spacing: SparksMetrics.spaceS) {
                    Image(systemName: "point.3.connected.trianglepath.dotted")
                        .font(SparksMetrics.captionFont)
                        .foregroundStyle(FlashStyle.accentText)
                    Text("\(ev.role ?? "Subagent") \u{00B7} \(ev.status ?? "spawned")")
                        .font(SparksMetrics.captionFont)
                        .foregroundStyle(FlashStyle.textPrimary)
                    Spacer(minLength: 0)
                    if let cid = ev.childThreadId {
                        Button("Inspect") { model.selectThread(cid) }
                            .font(SparksMetrics.captionFont)
                    }
                }
                .padding(SparksMetrics.spaceS)
                .background(
                    RoundedRectangle(cornerRadius: SparksMetrics.controlRadius, style: .continuous)
                        .fill(SparksMetrics.badgeFill(FlashStyle.accentText))
                )
            }

            // Assistant output markdown
            if !replyText.isEmpty {
                AiMarkdownView(text: replyText)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .padding(SparksMetrics.spaceM)
            }

            if let errMsg = run.errorMessage, !errMsg.isEmpty {
                Text(errMsg)
                    .font(SparksMetrics.captionFont)
                    .foregroundStyle(FlashStyle.statusDanger)
                    .padding(SparksMetrics.spaceS)
            }
        }
    }

    // MARK: Inline Approval, Secret & Repo MCP Trust Cards

    private func approvalCard(_ approval: SparksApproval, thread: SparksThread) -> some View {
        let tint = approval.risk == "destructive" ? FlashStyle.statusDanger : FlashStyle.statusWarning
        return VStack(alignment: .leading, spacing: SparksMetrics.spaceS) {
            HStack(spacing: SparksMetrics.spaceS) {
                Image(systemName: "exclamationmark.shield.fill")
                    .foregroundStyle(tint)
                Text("Approval Required \u{00B7} \(approval.toolName)")
                    .font(SparksMetrics.subtitleFont)
                    .foregroundStyle(FlashStyle.textPrimary)
                if thread.isRemote {
                    Text(model.controller.environmentLabel(for: thread.environmentId))
                        .font(SparksMetrics.microFont)
                        .foregroundStyle(FlashStyle.accentText)
                }
                Spacer(minLength: 0)
                Text(approval.risk.uppercased())
                    .font(SparksMetrics.microFont)
                    .foregroundStyle(tint)
            }
            Text(approval.summary)
                .font(SparksMetrics.monoFont)
                .foregroundStyle(FlashStyle.textSecondary)
                .lineLimit(SparksMetrics.threeLines)
            HStack(spacing: SparksMetrics.spaceS) {
                Button("Deny") {
                    model.decideApproval(approval, decision: "deny")
                }
                Button("Allow Once") {
                    model.decideApproval(approval, decision: "allow_once")
                }
                .buttonStyle(.borderedProminent)
                if approval.canAllowThread {
                    Button("Allow Thread") {
                        model.decideApproval(approval, decision: "allow_thread")
                    }
                }
            }
        }
        .padding(SparksMetrics.spaceM)
        .background(
            RoundedRectangle(cornerRadius: SparksMetrics.cardRadius, style: .continuous)
                .fill(SparksMetrics.badgeFill(tint))
        )
        .overlay(
            RoundedRectangle(cornerRadius: SparksMetrics.cardRadius, style: .continuous)
                .strokeBorder(SparksMetrics.badgeBorder(tint), lineWidth: SparksMetrics.dividerWidth)
        )
    }

    private func secretCard(_ prompt: SparksPendingSecretPrompt, thread: SparksThread) -> some View {
        VStack(alignment: .leading, spacing: SparksMetrics.spaceS) {
            HStack(spacing: SparksMetrics.spaceS) {
                Image(systemName: "key.fill")
                    .foregroundStyle(FlashStyle.statusWarning)
                Text("Private Secret Requested \u{00B7} \(prompt.label)")
                    .font(SparksMetrics.subtitleFont)
                if thread.isRemote {
                    Text(model.controller.environmentLabel(for: thread.environmentId))
                        .font(SparksMetrics.microFont)
                        .foregroundStyle(FlashStyle.accentText)
                }
                Spacer(minLength: 0)
                Text(prompt.delivery.uppercased())
                    .font(SparksMetrics.microFont)
                    .foregroundStyle(FlashStyle.textTertiary)
            }
            Text(prompt.reason)
                .font(SparksMetrics.captionFont)
                .foregroundStyle(FlashStyle.textSecondary)
            Text(
                thread.isRemote
                    ? "Sent end-to-end encrypted (padded) directly into remote process RAM; never saved to disk or history."
                    : "Delivered strictly in-memory; never saved to disk, SQLite, or chat history."
            )
            .font(SparksMetrics.microFont)
            .foregroundStyle(FlashStyle.textTertiary)
            HStack(spacing: SparksMetrics.spaceS) {
                SecureField(
                    "Enter private secret\u{2026}",
                    text: Binding(
                        get: { model.secretDraft(for: prompt.id) },
                        set: { model.setSecretDraft($0, for: prompt.id) }
                    )
                )
                .textFieldStyle(.roundedBorder)
                Button("Deny") { model.denySecretPrompt(prompt) }
                Button("Submit") { model.submitSecretPrompt(prompt) }
                    .buttonStyle(.borderedProminent)
                    .disabled(model.secretDraft(for: prompt.id).isEmpty)
            }
        }
        .padding(SparksMetrics.spaceM)
        .background(
            RoundedRectangle(cornerRadius: SparksMetrics.cardRadius, style: .continuous)
                .fill(SparksMetrics.badgeFill(FlashStyle.statusWarning))
        )
        .overlay(
            RoundedRectangle(cornerRadius: SparksMetrics.cardRadius, style: .continuous)
                .strokeBorder(
                    SparksMetrics.badgeBorder(FlashStyle.statusWarning), lineWidth: SparksMetrics.dividerWidth)
        )
    }

    private func repoMcpTrustBanner(projectId: String, manifest: SparksRepoMcpManifest) -> some View {
        HStack(spacing: SparksMetrics.spaceS) {
            Image(systemName: "lock.shield")
                .foregroundStyle(FlashStyle.statusWarning)
            VStack(alignment: .leading, spacing: SparksMetrics.spaceTiny) {
                Text("Untrusted repository .mcp.json (\(manifest.servers.count) server(s))")
                    .font(SparksMetrics.subtitleFont)
                Text("SHA-256: \(String(manifest.sha256Hex.prefix(16)))\u{2026}")
                    .font(SparksMetrics.monoBadgeFont)
                    .foregroundStyle(FlashStyle.textSecondary)
            }
            Spacer(minLength: 0)
            Button("Review") { model.sidebarTab = .mcp }
            Button("Trust") {
                _ = model.controller.approveProjectMcpTrust(projectId: projectId, sha256Hex: manifest.sha256Hex)
                model.reloadProjectAux()
            }
            .buttonStyle(.borderedProminent)
        }
        .padding(SparksMetrics.spaceM)
        .background(
            RoundedRectangle(cornerRadius: SparksMetrics.cardRadius, style: .continuous)
                .fill(SparksMetrics.badgeFill(FlashStyle.statusWarning))
        )
    }

    // MARK: Composer & Empty State

    private func composerBar(for thread: SparksThread) -> some View {
        VStack(spacing: SparksMetrics.spaceXS) {
            HStack(alignment: .bottom, spacing: SparksMetrics.spaceS) {
                TextField("Ask Flash Sparks, or type /review\u{2026}", text: $model.composerText, axis: .vertical)
                    .textFieldStyle(.plain)
                    .font(SparksMetrics.bodyFont)
                    .lineLimit(1...6)
                    .onSubmit { model.sendPrompt() }

                if thread.isRunning {
                    Button {
                        model.cancelActiveRun(threadId: thread.id)
                    } label: {
                        Image(systemName: "stop.circle.fill")
                            .font(SparksMetrics.titleFont)
                            .foregroundStyle(FlashStyle.statusDanger)
                    }
                    .buttonStyle(StitchPlainButtonStyle())
                    .help("Cancel Active Run")
                } else {
                    Button {
                        model.sendPrompt()
                    } label: {
                        Image(systemName: "arrow.up.circle.fill")
                            .font(SparksMetrics.titleFont)
                            .foregroundStyle(FlashStyle.accentText)
                    }
                    .buttonStyle(StitchPlainButtonStyle())
                    .disabled(
                        model.composerText.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
                            || (thread.isRemote && model.isRemoteBusy)
                    )
                    .help("Send Prompt (\u{2318}\u{21A9})")
                }
            }
            .padding(SparksMetrics.spaceM)
            .background(
                RoundedRectangle(cornerRadius: SparksMetrics.cardRadius, style: .continuous)
                    .fill(SparksMetrics.cardFill(dark: isDark))
            )
            .overlay(
                RoundedRectangle(cornerRadius: SparksMetrics.cardRadius, style: .continuous)
                    .strokeBorder(SparksMetrics.cardBorder(dark: isDark), lineWidth: SparksMetrics.dividerWidth)
            )
        }
        .padding(.horizontal, SparksMetrics.spaceL)
        .padding(.bottom, SparksMetrics.spaceL)
        .padding(.top, SparksMetrics.spaceS)
    }

    private var emptyState: some View {
        VStack(spacing: SparksMetrics.spaceM) {
            Spacer(minLength: 0)
            SparksEmblemView(size: SparksMetrics.emblemHeroSize)
            Text("Flash Sparks")
                .font(SparksMetrics.titleFont)
            Text(
                "Autonomous multi-agent coding workspace with isolated git worktrees, unified MCP Gateway, and multi-model reviews."
            )
            .font(SparksMetrics.captionFont)
            .foregroundStyle(FlashStyle.textSecondary)
            .multilineTextAlignment(.center)
            .frame(maxWidth: SparksMetrics.pillMaxWidth)
            HStack(spacing: SparksMetrics.spaceS) {
                Button("Add Workspace") { model.pickAndAddProject() }
                Button("New Thread") { model.createNewThread() }
                    .buttonStyle(.borderedProminent)
                    .disabled(model.controller.localProjects.isEmpty || model.isRemoteBusy)
            }
            if let err = model.controller.errorText, !err.isEmpty {
                Text(err)
                    .font(SparksMetrics.captionFont)
                    .foregroundStyle(FlashStyle.statusDanger)
                    .padding(SparksMetrics.spaceS)
                    .background(
                        RoundedRectangle(cornerRadius: SparksMetrics.controlRadius, style: .continuous)
                            .fill(SparksMetrics.badgeFill(FlashStyle.statusDanger))
                    )
            }
            Spacer(minLength: 0)
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
    }

    // MARK: Helpers

    private func pillBadge(icon: String, text: String, tint: Color) -> some View {
        HStack(spacing: SparksMetrics.spaceXS) {
            Image(systemName: icon)
                .font(SparksMetrics.microFont)
            Text(text)
                .font(SparksMetrics.captionFont)
                .lineLimit(SparksMetrics.singleLine)
        }
        .foregroundStyle(tint)
        .padding(.horizontal, SparksMetrics.spaceS)
        .padding(.vertical, SparksMetrics.spaceXS)
        .background(
            RoundedRectangle(cornerRadius: SparksMetrics.badgeRadius, style: .continuous)
                .fill(SparksMetrics.cardFill(dark: isDark))
        )
    }

    private func driverChoices(for thread: SparksThread) -> [(String, String)] {
        if thread.isRemote, let caps = model.remoteCapabilitiesByEnv[thread.effectiveEnvironmentId],
            !caps.drivers.isEmpty
        {
            return caps.drivers.map { d in
                (d.id, d.available ? d.label : "\(d.label) (Unavailable)")
            }
        }
        return driverChoices
    }

    private var driverChoices: [(String, String)] {
        [
            ("native", "Flash Native"),
            ("claude_cli", "Claude Code CLI"),
            ("codex_cli", "Codex CLI"),
            ("agy_cli", "Agy CLI"),
            ("acp_stdio", "ACP Stdio"),
        ]
    }

    private var policyChoices: [(String, String)] {
        [
            ("read_only", "Read-Only"),
            ("ask_on_write", "Ask on Write"),
            ("workspace_auto", "Workspace Auto"),
            ("full_access", "Full Access"),
        ]
    }

    private func driverLabel(_ id: String) -> String {
        driverChoices.first { $0.0 == id }?.1 ?? id
    }

    private func policyLabel(_ id: String) -> String {
        policyChoices.first { $0.0 == id }?.1 ?? id
    }

    private func prTint(_ checksState: String?) -> Color {
        switch checksState {
        case "success": return FlashStyle.statusSuccess
        case "failure": return FlashStyle.statusDanger
        case "pending": return FlashStyle.statusWarning
        default: return FlashStyle.textSecondary
        }
    }
}
