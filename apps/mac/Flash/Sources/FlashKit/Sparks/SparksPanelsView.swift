import SwiftUI

/// Per-project MCP Hub scope toggles + SHA-256 repository `.mcp.json` Trust Card.
struct SparksProjectMcpView: View {
    @Bindable var model: SparksWorkspaceModel
    private var isDark: Bool { FlashThemeStore.shared.isDarkTheme }

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: SparksMetrics.spaceL) {
                HStack {
                    VStack(alignment: .leading, spacing: SparksMetrics.spaceTiny) {
                        Text("Unified MCP Gateway Scope")
                            .font(SparksMetrics.titleFont)
                        Text(
                            "Upstream credentials remain inside Flash MCP Hub; all drivers connect strictly via loopback /s/<server>."
                        )
                        .font(SparksMetrics.captionFont)
                        .foregroundStyle(FlashStyle.textSecondary)
                    }
                    Spacer(minLength: 0)
                    Button("Refresh") { model.reloadProjectAux() }
                }

                if let project = model.activeProject, let status = model.projectMcpStatus {
                    if let untrusted = status.untrustedManifest {
                        trustReviewCard(projectId: project.id, manifest: untrusted)
                    } else if status.repoManifestTrusted {
                        HStack {
                            Image(systemName: "checkmark.shield.fill")
                                .foregroundStyle(FlashStyle.statusSuccess)
                            Text("Repository .mcp.json is trusted for \(project.name)")
                                .font(SparksMetrics.subtitleFont)
                            Spacer(minLength: 0)
                            Button("Revoke Trust", role: .destructive) {
                                _ = model.controller.revokeProjectMcpTrust(projectId: project.id)
                                model.reloadProjectAux()
                            }
                        }
                        .padding(SparksMetrics.spaceM)
                        .background(
                            RoundedRectangle(cornerRadius: SparksMetrics.cardRadius, style: .continuous)
                                .fill(SparksMetrics.badgeFill(FlashStyle.statusSuccess))
                        )
                    }

                    VStack(alignment: .leading, spacing: SparksMetrics.spaceS) {
                        Text("Global Hub Servers (Project Override)")
                            .font(SparksMetrics.subtitleFont)
                        if status.globalEnabledServers.isEmpty {
                            Text("No upstream servers enabled in Flash MCP Hub.")
                                .font(SparksMetrics.captionFont)
                                .foregroundStyle(FlashStyle.textTertiary)
                        } else {
                            ForEach(status.globalEnabledServers, id: \.self) { srv in
                                let active = status.activeServers.contains(srv)
                                HStack {
                                    Text(srv)
                                        .font(SparksMetrics.monoBadgeFont)
                                    Spacer(minLength: 0)
                                    Toggle(
                                        "",
                                        isOn: Binding(
                                            get: { active },
                                            set: { next in
                                                _ = model.controller.setProjectMcpOverride(
                                                    projectId: project.id, serverName: srv, enabled: next)
                                                model.reloadProjectAux()
                                            }
                                        )
                                    )
                                    .labelsHidden()
                                }
                                .padding(SparksMetrics.spaceS)
                                .background(
                                    RoundedRectangle(cornerRadius: SparksMetrics.controlRadius, style: .continuous)
                                        .fill(SparksMetrics.cardFill(dark: isDark))
                                )
                            }
                        }
                    }
                } else {
                    Text("Select a project workspace to manage MCP server scope.")
                        .font(SparksMetrics.captionFont)
                        .foregroundStyle(FlashStyle.textTertiary)
                }
            }
            .padding(SparksMetrics.spaceXL)
        }
    }

    private func trustReviewCard(projectId: String, manifest: SparksRepoMcpManifest) -> some View {
        VStack(alignment: .leading, spacing: SparksMetrics.spaceS) {
            HStack {
                Image(systemName: "exclamationmark.shield.fill")
                    .foregroundStyle(FlashStyle.statusWarning)
                Text("Review Repository .mcp.json Before Enabling")
                    .font(SparksMetrics.subtitleFont)
                Spacer(minLength: 0)
            }
            Text("SHA-256: \(manifest.sha256Hex)")
                .font(SparksMetrics.monoBadgeFont)
                .foregroundStyle(FlashStyle.textSecondary)
                .textSelection(.enabled)
            ForEach(manifest.servers) { entry in
                VStack(alignment: .leading, spacing: SparksMetrics.spaceTiny) {
                    Text(entry.name)
                        .font(SparksMetrics.subtitleFont)
                    if let url = entry.transport.url {
                        Text("HTTP: \(url)")
                            .font(SparksMetrics.monoBadgeFont)
                            .foregroundStyle(FlashStyle.textSecondary)
                    } else if let cmd = entry.transport.command {
                        Text("Stdio: \(cmd) \((entry.transport.args ?? []).joined(separator: " "))")
                            .font(SparksMetrics.monoBadgeFont)
                            .foregroundStyle(FlashStyle.textSecondary)
                    }
                }
                .padding(SparksMetrics.spaceS)
                .background(
                    RoundedRectangle(cornerRadius: SparksMetrics.badgeRadius, style: .continuous)
                        .fill(SparksMetrics.codeWellFill(dark: isDark))
                )
            }
            HStack {
                Spacer(minLength: 0)
                Button("Approve Trust for This Hash") {
                    _ = model.controller.approveProjectMcpTrust(projectId: projectId, sha256Hex: manifest.sha256Hex)
                    model.reloadProjectAux()
                }
                .buttonStyle(.borderedProminent)
            }
        }
        .padding(SparksMetrics.spaceM)
        .background(
            RoundedRectangle(cornerRadius: SparksMetrics.cardRadius, style: .continuous)
                .fill(SparksMetrics.badgeFill(FlashStyle.statusWarning))
        )
    }
}

/// Scheduled automations panel (`interval` / `cron` / `one_shot`, never permits `full_access`).
struct SparksAutomationsView: View {
    @Bindable var model: SparksWorkspaceModel
    private var isDark: Bool { FlashThemeStore.shared.isDarkTheme }

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: SparksMetrics.spaceL) {
                HStack {
                    VStack(alignment: .leading, spacing: SparksMetrics.spaceTiny) {
                        Text("Scheduled Automations")
                            .font(SparksMetrics.titleFont)
                        Text(
                            "Zero background threads when idle; one lazy scheduler runs while automations are enabled."
                        )
                        .font(SparksMetrics.captionFont)
                        .foregroundStyle(FlashStyle.textSecondary)
                    }
                    Spacer(minLength: 0)
                    Button("New Automation") { model.showingNewAutomationSheet = true }
                        .buttonStyle(.borderedProminent)
                        .disabled(model.activeProject == nil)
                }

                if model.controller.automations.isEmpty {
                    Text("No automations configured yet.")
                        .font(SparksMetrics.captionFont)
                        .foregroundStyle(FlashStyle.textTertiary)
                } else {
                    ForEach(model.controller.automations) { auto in
                        HStack(spacing: SparksMetrics.spaceM) {
                            VStack(alignment: .leading, spacing: SparksMetrics.spaceTiny) {
                                Text(auto.name)
                                    .font(SparksMetrics.subtitleFont)
                                Text("\(auto.driver) \u{00B7} \(auto.approvalPolicy)")
                                    .font(SparksMetrics.captionFont)
                                    .foregroundStyle(FlashStyle.textSecondary)
                            }
                            Spacer(minLength: 0)
                            Button("Run Now") {
                                if let tid = model.controller.runAutomationNow(id: auto.id) {
                                    model.sidebarTab = .threads
                                    model.selectThread(tid)
                                }
                            }
                            Toggle(
                                "",
                                isOn: Binding(
                                    get: { auto.enabled },
                                    set: { _ = model.controller.toggleAutomation(id: auto.id, enabled: $0) }
                                )
                            )
                            .labelsHidden()
                            Button(role: .destructive) {
                                _ = model.controller.deleteAutomation(id: auto.id)
                            } label: {
                                Image(systemName: "trash")
                            }
                            .buttonStyle(StitchPlainButtonStyle())
                        }
                        .padding(SparksMetrics.spaceM)
                        .background(
                            RoundedRectangle(cornerRadius: SparksMetrics.cardRadius, style: .continuous)
                                .fill(SparksMetrics.cardFill(dark: isDark))
                        )
                    }
                }
            }
            .padding(SparksMetrics.spaceXL)
        }
    }
}

/// Discovered `SKILL.md` browser with 1-click `@skill` insertion into composer.
struct SparksSkillsView: View {
    @Bindable var model: SparksWorkspaceModel
    private var isDark: Bool { FlashThemeStore.shared.isDarkTheme }

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: SparksMetrics.spaceL) {
                HStack {
                    Text("Workspace & User Skills")
                        .font(SparksMetrics.titleFont)
                    Spacer(minLength: 0)
                    Button("Refresh") { model.reloadProjectAux() }
                }
                if model.skills.isEmpty {
                    Text("No SKILL.md files discovered in .flash/skills, .agents/skills, or Flash data folder.")
                        .font(SparksMetrics.captionFont)
                        .foregroundStyle(FlashStyle.textTertiary)
                } else {
                    ForEach(model.skills) { skill in
                        HStack(spacing: SparksMetrics.spaceM) {
                            VStack(alignment: .leading, spacing: SparksMetrics.spaceTiny) {
                                Text(skill.name)
                                    .font(SparksMetrics.subtitleFont)
                                Text(skill.description)
                                    .font(SparksMetrics.captionFont)
                                    .foregroundStyle(FlashStyle.textSecondary)
                                    .lineLimit(SparksMetrics.twoLines)
                            }
                            Spacer(minLength: 0)
                            Button("Use @\(skill.id)") {
                                model.composerText += (model.composerText.isEmpty ? "" : " ") + "@\(skill.id) "
                                model.sidebarTab = .threads
                            }
                        }
                        .padding(SparksMetrics.spaceM)
                        .background(
                            RoundedRectangle(cornerRadius: SparksMetrics.cardRadius, style: .continuous)
                                .fill(SparksMetrics.cardFill(dark: isDark))
                        )
                    }
                }
            }
            .padding(SparksMetrics.spaceXL)
        }
    }
}

// MARK: Modal Sheets

struct SparksCreatePrSheet: View {
    @Bindable var model: SparksWorkspaceModel
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        VStack(alignment: .leading, spacing: SparksMetrics.spaceM) {
            Text("Create GitHub Pull Request")
                .font(SparksMetrics.titleFont)
            TextField("PR Title", text: $model.prTitleDraft)
                .textFieldStyle(.roundedBorder)
            TextEditor(text: $model.prBodyDraft)
                .font(SparksMetrics.bodyFont)
                .frame(minHeight: SparksMetrics.composerMaxHeight)
            Toggle("Create as Draft PR", isOn: $model.prDraftToggle)
            HStack {
                Spacer(minLength: 0)
                Button("Cancel") { dismiss() }
                Button("Create PR") {
                    guard let tid = model.selectedThreadId else { return }
                    model.createPullRequest(
                        threadId: tid,
                        title: model.prTitleDraft,
                        body: model.prBodyDraft,
                        draft: model.prDraftToggle
                    ) {
                        dismiss()
                    }
                }
                .buttonStyle(.borderedProminent)
                .disabled(
                    model.prTitleDraft.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
                        || model.isRemoteBusy
                )
            }
        }
        .padding(SparksMetrics.spaceXL)
        .frame(width: SparksMetrics.sheetWidth)
    }
}

struct SparksMultiReviewSheet: View {
    @Bindable var model: SparksWorkspaceModel
    @Environment(\.dismiss) private var dismiss
    @State private var useNative = true
    @State private var useClaude = true
    @State private var useCodex = false

    var body: some View {
        VStack(alignment: .leading, spacing: SparksMetrics.spaceM) {
            Text("Parallel Multi-Model /review")
                .font(SparksMetrics.titleFont)
            Text("Launches up to 3 read-only Plan-mode reviewer subagents in parallel against this worktree's diff.")
                .font(SparksMetrics.captionFont)
                .foregroundStyle(FlashStyle.textSecondary)
            Toggle("Flash Native Reviewer", isOn: $useNative)
            Toggle("Claude Code CLI Reviewer", isOn: $useClaude)
            Toggle("Codex CLI Reviewer", isOn: $useCodex)
            HStack {
                Spacer(minLength: 0)
                Button("Cancel") { dismiss() }
                Button("Launch Review") {
                    guard let tid = model.selectedThreadId else { return }
                    var list: [(String, String, String)] = []
                    if useNative { list.append(("Native Review", "native", "")) }
                    if useClaude { list.append(("Claude Review", "claude_cli", "")) }
                    if useCodex { list.append(("Codex Review", "codex_cli", "")) }
                    if !list.isEmpty, model.controller.runMultiReview(threadId: tid, reviewers: list) {
                        model.rightTab = .subagents
                        model.isInspectorVisible = true
                        model.reloadSelectedThread()
                        dismiss()
                    }
                }
                .buttonStyle(.borderedProminent)
                .disabled(!useNative && !useClaude && !useCodex)
            }
        }
        .padding(SparksMetrics.spaceXL)
        .frame(width: SparksMetrics.sheetWidth)
    }
}

struct SparksNewAutomationSheet: View {
    @Bindable var model: SparksWorkspaceModel
    @Environment(\.dismiss) private var dismiss
    @State private var name = ""
    @State private var prompt = ""
    @State private var driver = "native"
    @State private var policy = "read_only"
    @State private var hours = 24

    var body: some View {
        VStack(alignment: .leading, spacing: SparksMetrics.spaceM) {
            Text("New Scheduled Automation")
                .font(SparksMetrics.titleFont)
            TextField("Name (e.g. Nightly Audit)", text: $name)
                .textFieldStyle(.roundedBorder)
            TextField("Prompt", text: $prompt, axis: .vertical)
                .textFieldStyle(.roundedBorder)
                .lineLimit(2...5)
            Picker("Policy", selection: $policy) {
                Text("Read-Only").tag("read_only")
                Text("Ask on Write").tag("ask_on_write")
                Text("Workspace Auto").tag("workspace_auto")
            }
            Stepper("Every \(hours) hour(s)", value: $hours, in: 1...168)
            HStack {
                Spacer(minLength: 0)
                Button("Cancel") { dismiss() }
                Button("Save Automation") {
                    guard let pid = model.activeProject?.id else { return }
                    if model.controller.saveAutomation(
                        projectId: pid,
                        name: name,
                        prompt: prompt,
                        driver: driver,
                        everySecs: UInt64(hours) * SparksMetrics.secondsPerHour,
                        approvalPolicy: policy)
                    {
                        dismiss()
                    }
                }
                .buttonStyle(.borderedProminent)
                .disabled(
                    name.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
                        || prompt.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
            }
        }
        .padding(SparksMetrics.spaceXL)
        .frame(width: SparksMetrics.sheetWidth)
    }
}
