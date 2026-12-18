import SwiftUI

/// Left sidebar for Flash Sparks: brand header, workspace picker, navigation tabs, inbox filters,
/// and nested parent -> child thread hierarchy.
struct SparksSidebarView: View {
    @Bindable var model: SparksWorkspaceModel
    private var isDark: Bool { FlashThemeStore.shared.isDarkTheme }

    var body: some View {
        VStack(spacing: 0) {
            header
            Divider().overlay(FlashStyle.strokeDivider)
            navTabs
            Divider().overlay(FlashStyle.strokeDivider)
            projectSelector
            environmentSelector
            if model.sidebarTab == .threads {
                searchBar
                filterBar
                threadList
            } else {
                Spacer(minLength: 0)
            }
            footerBar
        }
        .background(FlashStyle.bgSidebar)
    }

    private var header: some View {
        HStack(spacing: SparksMetrics.spaceS) {
            FlashStyle.clear.frame(width: SparksMetrics.trafficLightClearance)
            SparksEmblemView(size: SparksMetrics.emblemSize)
            Text("Flash Sparks")
                .font(SparksMetrics.titleFont)
                .foregroundStyle(FlashStyle.textPrimary)
                .lineLimit(SparksMetrics.singleLine)
            Spacer(minLength: 0)
            Button {
                model.createNewThread()
            } label: {
                Image(systemName: "square.and.pencil")
                    .font(SparksMetrics.subtitleFont)
                    .foregroundStyle(FlashStyle.textSecondary)
                    .frame(width: SparksMetrics.iconButtonSize, height: SparksMetrics.iconButtonSize)
            }
            .buttonStyle(StitchPlainButtonStyle())
            .help("New Thread")
            .accessibilityIdentifier("flash.sparks.newThread")
        }
        .padding(.horizontal, SparksMetrics.spaceM)
        .frame(height: SparksMetrics.toolbarHeight)
    }

    private var navTabs: some View {
        HStack(spacing: SparksMetrics.spaceXS) {
            ForEach(SparksSidebarTab.allCases) { tab in
                let active = model.sidebarTab == tab
                Button {
                    model.sidebarTab = tab
                    if tab == .mcp || tab == .skills {
                        model.reloadProjectAux()
                    }
                } label: {
                    Image(systemName: tab.symbol)
                        .font(SparksMetrics.subtitleFont)
                        .foregroundStyle(active ? FlashStyle.accentText : FlashStyle.textSecondary)
                        .frame(maxWidth: .infinity)
                        .frame(height: SparksMetrics.iconButtonSize)
                        .background(
                            RoundedRectangle(cornerRadius: SparksMetrics.controlRadius, style: .continuous)
                                .fill(SparksMetrics.rowFill(selected: active, dark: isDark))
                        )
                }
                .buttonStyle(StitchPlainButtonStyle())
                .help(tab.rawValue)
                .accessibilityIdentifier("flash.sparks.tab.\(tab.rawValue.lowercased())")
            }
        }
        .padding(.horizontal, SparksMetrics.spaceS)
        .padding(.vertical, SparksMetrics.spaceXS)
    }

    private var projectSelector: some View {
        HStack(spacing: SparksMetrics.spaceXS) {
            Menu {
                Button("All Workspaces") { model.selectProject(nil) }
                Divider()
                ForEach(model.controller.localProjects) { project in
                    Button(project.name) { model.selectProject(project.id) }
                }
                Divider()
                Button("Add Workspace Folder\u{2026}") { model.pickAndAddProject() }
            } label: {
                HStack(spacing: SparksMetrics.spaceXS) {
                    Image(systemName: "folder.fill")
                        .font(SparksMetrics.captionFont)
                        .foregroundStyle(FlashStyle.accentText)
                    Text(
                        model.selectedProjectId.flatMap { pid in
                            model.controller.projects.first { $0.id == pid }?.name
                        } ?? "All Workspaces"
                    )
                    .font(SparksMetrics.subtitleFont)
                    .foregroundStyle(FlashStyle.textPrimary)
                    .lineLimit(SparksMetrics.singleLine)
                    Spacer(minLength: 0)
                    Image(systemName: "chevron.up.chevron.down")
                        .font(SparksMetrics.microFont)
                        .foregroundStyle(FlashStyle.textTertiary)
                }
                .padding(.horizontal, SparksMetrics.spaceS)
                .padding(.vertical, SparksMetrics.spaceXS)
                .background(
                    RoundedRectangle(cornerRadius: SparksMetrics.controlRadius, style: .continuous)
                        .fill(SparksMetrics.cardFill(dark: isDark))
                )
            }
            .menuStyle(.borderlessButton)

            Button {
                model.pickAndAddProject()
            } label: {
                Image(systemName: "plus")
                    .font(SparksMetrics.captionFont)
                    .foregroundStyle(FlashStyle.textSecondary)
                    .frame(width: SparksMetrics.iconButtonSize, height: SparksMetrics.iconButtonSize)
            }
            .buttonStyle(StitchPlainButtonStyle())
            .help("Add Workspace Folder")
            .accessibilityIdentifier("flash.sparks.addProject")
        }
        .padding(.horizontal, SparksMetrics.spaceS)
        .padding(.top, SparksMetrics.spaceS)
        .padding(.bottom, SparksMetrics.spaceXS)
    }

    private var environmentSelector: some View {
        let hasPendingPair = !model.controller.pendingPairApprovals.isEmpty
        return HStack(spacing: SparksMetrics.spaceXS) {
            Menu {
                Button("This Mac (Local)") { model.selectEnvironment("local") }
                if !model.controller.outboundEnvironments.isEmpty {
                    Divider()
                    ForEach(model.controller.outboundEnvironments) { env in
                        Button("\(env.label) (\(env.isOnline ? "Online" : env.status))") {
                            model.selectEnvironment(env.id)
                        }
                    }
                }
                Divider()
                Button("Machines & Pairing\u{2026}") {
                    model.showingMachinesSheet = true
                }
            } label: {
                HStack(spacing: SparksMetrics.spaceXS) {
                    Image(systemName: model.selectedEnvironmentId == "local" ? "laptopcomputer" : "network")
                        .font(SparksMetrics.captionFont)
                        .foregroundStyle(
                            model.selectedEnvironmentId == "local" ? FlashStyle.textSecondary : FlashStyle.accentText
                        )
                    Text(model.selectedEnvironmentLabel)
                        .font(SparksMetrics.captionFont)
                        .foregroundStyle(FlashStyle.textPrimary)
                        .lineLimit(SparksMetrics.singleLine)
                    Spacer(minLength: 0)
                    Image(systemName: "chevron.up.chevron.down")
                        .font(SparksMetrics.microFont)
                        .foregroundStyle(FlashStyle.textTertiary)
                }
                .padding(.horizontal, SparksMetrics.spaceS)
                .padding(.vertical, SparksMetrics.spaceXS)
                .background(
                    RoundedRectangle(cornerRadius: SparksMetrics.controlRadius, style: .continuous)
                        .fill(SparksMetrics.cardFill(dark: isDark))
                )
            }
            .menuStyle(.borderlessButton)

            Button {
                model.showingMachinesSheet = true
            } label: {
                ZStack(alignment: .topTrailing) {
                    Image(systemName: "network")
                        .font(SparksMetrics.captionFont)
                        .foregroundStyle(hasPendingPair ? FlashStyle.statusWarning : FlashStyle.textSecondary)
                        .frame(width: SparksMetrics.iconButtonSize, height: SparksMetrics.iconButtonSize)
                    if hasPendingPair {
                        Circle()
                            .fill(FlashStyle.statusWarning)
                            .frame(width: SparksMetrics.statusDotSize, height: SparksMetrics.statusDotSize)
                    }
                }
            }
            .buttonStyle(StitchPlainButtonStyle())
            .help("Remote Machines & Pairing")
            .accessibilityIdentifier("flash.sparks.machines")
        }
        .padding(.horizontal, SparksMetrics.spaceS)
        .padding(.bottom, SparksMetrics.spaceS)
    }

    private var searchBar: some View {
        HStack(spacing: SparksMetrics.spaceXS) {
            Image(systemName: "magnifyingglass")
                .font(SparksMetrics.microFont)
                .foregroundStyle(FlashStyle.textTertiary)
            TextField("Search sessions across machines\u{2026}", text: $model.searchQuery)
                .textFieldStyle(.plain)
                .font(SparksMetrics.captionFont)
                .accessibilityIdentifier("flash.sparks.search")
            if !model.searchQuery.isEmpty {
                Button {
                    model.searchQuery = ""
                } label: {
                    Image(systemName: "xmark.circle.fill")
                        .font(SparksMetrics.microFont)
                        .foregroundStyle(FlashStyle.textTertiary)
                }
                .buttonStyle(StitchPlainButtonStyle())
            }
        }
        .padding(.horizontal, SparksMetrics.spaceS)
        .padding(.vertical, SparksMetrics.spaceXS)
        .background(
            RoundedRectangle(cornerRadius: SparksMetrics.controlRadius, style: .continuous)
                .fill(SparksMetrics.cardFill(dark: isDark))
        )
        .padding(.horizontal, SparksMetrics.spaceS)
        .padding(.bottom, SparksMetrics.spaceXS)
    }

    private var filterBar: some View {
        HStack(spacing: SparksMetrics.spaceXS) {
            ForEach(SparksInboxFilter.allCases) { filter in
                let active = model.inboxFilter == filter
                Button {
                    model.inboxFilter = filter
                } label: {
                    Text(filter.rawValue)
                        .font(SparksMetrics.microFont)
                        .foregroundStyle(active ? FlashStyle.accentText : FlashStyle.textSecondary)
                        .padding(.horizontal, SparksMetrics.spaceS)
                        .padding(.vertical, SparksMetrics.spaceTiny)
                        .background(
                            RoundedRectangle(cornerRadius: SparksMetrics.badgeRadius, style: .continuous)
                                .fill(SparksMetrics.rowFill(selected: active, dark: isDark))
                        )
                }
                .buttonStyle(StitchPlainButtonStyle())
            }
            Spacer(minLength: 0)
        }
        .padding(.horizontal, SparksMetrics.spaceS)
        .padding(.bottom, SparksMetrics.spaceXS)
    }

    private var threadList: some View {
        ScrollView {
            LazyVStack(alignment: .leading, spacing: SparksMetrics.spaceXS) {
                let outbound = model.controller.outboundEnvironments
                if outbound.isEmpty {
                    if model.filteredRootThreads.isEmpty {
                        Text(model.controller.localProjects.isEmpty ? "Add a workspace to start." : "No threads yet.")
                            .font(SparksMetrics.captionFont)
                            .foregroundStyle(FlashStyle.textTertiary)
                            .padding(SparksMetrics.spaceM)
                    } else {
                        ForEach(model.filteredRootThreads) { thread in
                            threadRow(thread, isChild: false)
                            ForEach(model.visibleChildren(of: thread.id)) { child in
                                threadRow(child, isChild: true)
                            }
                        }
                    }
                } else {
                    // Unified T3 Connect multi-machine grouped sidebar
                    machineSection(
                        envId: "local",
                        label: "This Mac",
                        isOnline: true,
                        isRemote: false,
                        threads: model.filteredRootThreads(forEnvironment: "local")
                    )
                    ForEach(outbound) { env in
                        machineSection(
                            envId: env.id,
                            label: env.label,
                            isOnline: env.isOnline,
                            isRemote: true,
                            threads: model.filteredRootThreads(forEnvironment: env.id)
                        )
                    }
                }
            }
            .padding(.horizontal, SparksMetrics.spaceS)
            .padding(.vertical, SparksMetrics.spaceXS)
        }
    }

    private func machineSection(
        envId: String,
        label: String,
        isOnline: Bool,
        isRemote: Bool,
        threads: [SparksThread]
    ) -> some View {
        let collapsed = model.collapsedEnvironmentIds.contains(envId)
        let activeCount = threads.filter { $0.status == "running" || $0.status == "waiting_approval" }.count
        return VStack(alignment: .leading, spacing: SparksMetrics.spaceTiny) {
            HStack(spacing: SparksMetrics.spaceXS) {
                Button {
                    model.toggleEnvironmentCollapsed(envId)
                } label: {
                    HStack(spacing: SparksMetrics.spaceXS) {
                        Image(systemName: collapsed ? "chevron.right" : "chevron.down")
                            .font(SparksMetrics.microFont)
                            .foregroundStyle(FlashStyle.textTertiary)
                        Circle()
                            .fill(isOnline ? FlashStyle.statusSuccess : FlashStyle.textTertiary)
                            .frame(width: SparksMetrics.statusDotSize, height: SparksMetrics.statusDotSize)
                        Text(label)
                            .font(SparksMetrics.captionFont)
                            .foregroundStyle(FlashStyle.textSecondary)
                            .lineLimit(SparksMetrics.singleLine)
                        if activeCount > 0 {
                            Text("\(activeCount)")
                                .font(SparksMetrics.microFont)
                                .foregroundStyle(FlashStyle.accentText)
                                .padding(.horizontal, SparksMetrics.spaceXS)
                                .background(
                                    RoundedRectangle(cornerRadius: SparksMetrics.badgeRadius, style: .continuous)
                                        .fill(SparksMetrics.badgeFill(FlashStyle.accentText))
                                )
                        }
                    }
                }
                .buttonStyle(StitchPlainButtonStyle())
                Spacer(minLength: 0)
                if isRemote {
                    Button {
                        model.syncRemoteSessions(for: envId, userInitiated: true)
                    } label: {
                        Image(systemName: "arrow.clockwise")
                            .font(SparksMetrics.microFont)
                            .foregroundStyle(FlashStyle.textTertiary)
                    }
                    .buttonStyle(StitchPlainButtonStyle())
                    .help("Sync sessions from \(label)")

                    let remoteProjects = model.remoteProjectsByEnv[envId] ?? []
                    if !remoteProjects.isEmpty {
                        Menu {
                            ForEach(remoteProjects) { rp in
                                Button("New on \(rp.name)") {
                                    model.createThreadOnRemote(
                                        environmentId: envId,
                                        remoteProjectId: rp.id,
                                        remoteProjectName: rp.name
                                    )
                                }
                            }
                        } label: {
                            Image(systemName: "plus")
                                .font(SparksMetrics.microFont)
                                .foregroundStyle(FlashStyle.accentText)
                        }
                        .menuStyle(.borderlessButton)
                        .help("New thread on \(label)")
                    }
                } else {
                    Button {
                        model.selectEnvironment("local")
                        model.createNewThread()
                    } label: {
                        Image(systemName: "plus")
                            .font(SparksMetrics.microFont)
                            .foregroundStyle(FlashStyle.textSecondary)
                    }
                    .buttonStyle(StitchPlainButtonStyle())
                    .help("New local thread")
                }
            }
            .padding(.horizontal, SparksMetrics.spaceXS)
            .padding(.top, SparksMetrics.spaceXS)

            if !collapsed {
                if threads.isEmpty {
                    Text(isRemote ? "No synced sessions" : "No local threads")
                        .font(SparksMetrics.microFont)
                        .foregroundStyle(FlashStyle.textTertiary)
                        .padding(.leading, SparksMetrics.spaceM)
                        .padding(.vertical, SparksMetrics.spaceTiny)
                } else {
                    ForEach(threads) { thread in
                        threadRow(thread, isChild: false)
                        ForEach(model.visibleChildren(of: thread.id)) { child in
                            threadRow(child, isChild: true)
                        }
                    }
                }
            }
        }
    }

    private func threadRow(_ thread: SparksThread, isChild: Bool) -> some View {
        let selected = model.selectedThreadId == thread.id
        return Button {
            model.selectThread(thread.id)
        } label: {
            HStack(spacing: SparksMetrics.spaceS) {
                Circle()
                    .fill(statusColor(for: thread.status))
                    .frame(width: SparksMetrics.statusDotSize, height: SparksMetrics.statusDotSize)

                VStack(alignment: .leading, spacing: SparksMetrics.spaceTiny) {
                    HStack(spacing: SparksMetrics.spaceXS) {
                        if let role = thread.role, !role.isEmpty {
                            Text(role)
                                .font(SparksMetrics.microFont)
                                .foregroundStyle(FlashStyle.accentText)
                                .padding(.horizontal, SparksMetrics.spaceXS)
                                .background(
                                    RoundedRectangle(cornerRadius: SparksMetrics.badgeRadius, style: .continuous)
                                        .fill(SparksMetrics.badgeFill(FlashStyle.accentText))
                                )
                        }
                        Text(thread.title)
                            .font(SparksMetrics.subtitleFont)
                            .foregroundStyle(FlashStyle.textPrimary)
                            .lineLimit(SparksMetrics.singleLine)
                    }
                    HStack(spacing: SparksMetrics.spaceXS) {
                        if thread.isRemote {
                            Text(model.controller.environmentLabel(for: thread.environmentId))
                                .font(SparksMetrics.microFont)
                                .foregroundStyle(FlashStyle.accentText)
                                .lineLimit(SparksMetrics.singleLine)
                        }
                        Text(driverShortLabel(thread.driver))
                            .font(SparksMetrics.microFont)
                            .foregroundStyle(FlashStyle.textTertiary)
                        if thread.effectiveMode == "plan" {
                            Text("Read-Only")
                                .font(SparksMetrics.microFont)
                                .foregroundStyle(FlashStyle.statusWarning)
                        }
                        if thread.linkedPrUrl != nil {
                            Text("PR")
                                .font(SparksMetrics.microFont)
                                .foregroundStyle(FlashStyle.statusSuccess)
                        }
                    }
                }
                Spacer(minLength: 0)
                if thread.unread {
                    Circle()
                        .fill(FlashStyle.accentText)
                        .frame(width: SparksMetrics.statusDotSize, height: SparksMetrics.statusDotSize)
                }
            }
            .padding(.leading, isChild ? SparksMetrics.childIndent : SparksMetrics.spaceS)
            .padding(.trailing, SparksMetrics.spaceS)
            .padding(.vertical, SparksMetrics.spaceS)
            .background(
                RoundedRectangle(cornerRadius: SparksMetrics.controlRadius, style: .continuous)
                    .fill(SparksMetrics.rowFill(selected: selected, dark: isDark))
            )
        }
        .buttonStyle(StitchPlainButtonStyle())
        .contextMenu {
            Button(thread.pinned ? "Unpin Thread" : "Pin Thread") {
                Task { @MainActor in
                    _ = await model.controller.updateThreadAsync(threadId: thread.id, pinned: !thread.pinned)
                }
            }
            Button("Archive Thread") {
                Task { @MainActor in
                    _ = await model.controller.updateThreadAsync(threadId: thread.id, archived: true)
                    if model.selectedThreadId == thread.id { model.selectThread(nil) }
                }
            }
            Divider()
            Button("Delete Thread", role: .destructive) {
                Task { @MainActor in
                    _ = await model.controller.deleteThreadAsync(
                        threadId: thread.id, force: true, deleteRemote: thread.isRemote)
                    if model.selectedThreadId == thread.id { model.selectThread(nil) }
                }
            }
        }
    }

    private var footerBar: some View {
        HStack(spacing: SparksMetrics.spaceS) {
            if let presence = model.controller.presence {
                Circle()
                    .fill(presence.isIdle ? FlashStyle.textTertiary : FlashStyle.statusSuccess)
                    .frame(width: SparksMetrics.statusDotSize, height: SparksMetrics.statusDotSize)
                Text(presence.pillLabel.isEmpty ? "Idle" : presence.pillLabel)
                    .font(SparksMetrics.captionFont)
                    .foregroundStyle(FlashStyle.textSecondary)
                    .lineLimit(SparksMetrics.singleLine)
            }
            Spacer(minLength: 0)
            if let openSettings = model.onOpenSettings {
                Button {
                    openSettings()
                } label: {
                    Image(systemName: "gearshape")
                        .font(SparksMetrics.captionFont)
                        .foregroundStyle(FlashStyle.textSecondary)
                }
                .buttonStyle(StitchPlainButtonStyle())
                .help("Agents Settings")
            }
        }
        .padding(.horizontal, SparksMetrics.spaceM)
        .padding(.vertical, SparksMetrics.spaceS)
        .overlay(alignment: .top) {
            Rectangle().fill(FlashStyle.strokeDivider).frame(height: SparksMetrics.dividerWidth)
        }
    }

    private func statusColor(for status: String) -> Color {
        switch status {
        case "running": return FlashStyle.accentText
        case "waiting_approval": return FlashStyle.statusWarning
        case "completed": return FlashStyle.statusSuccess
        case "failed": return FlashStyle.statusDanger
        default: return FlashStyle.textTertiary
        }
    }

    private func driverShortLabel(_ driver: String) -> String {
        switch driver {
        case "claude_cli": return "Claude CLI"
        case "codex_cli": return "Codex CLI"
        case "agy_cli": return "Agy CLI"
        case "acp_stdio": return "ACP"
        default: return "Native"
        }
    }
}
