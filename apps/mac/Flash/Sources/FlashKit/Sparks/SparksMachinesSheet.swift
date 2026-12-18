import AppKit
import SwiftUI

/// Machines & Pairing modal sheet for Flash Sparks Phase 2:
/// - **Share This Mac (Host):** loopback daemon toggle, 1-click private Tailscale Serve, 120s
///   Vaudenay visual SAS pairing window with live Approve/Reject cards, 5-min single-use
///   `flash-link://` generator, and per-project `remote_exposed` switches.
/// - **Link Another Machine (Client):** Tailscale tailnet peer discovery, interactive visual SAS
///   pairing (`XXX-XXX`), and 1-paste `flash-link://` instant link.
/// - **Paired Machines:** live status, latency ping, client policy cap, auto-connect toggle,
///   explicit local -> remote project links, and immediate Unlink & Revoke.
struct SparksMachinesSheet: View {
    @Bindable var model: SparksWorkspaceModel
    @Environment(\.dismiss) private var dismiss
    private var isDark: Bool { FlashThemeStore.shared.isDarkTheme }

    @State private var endpointDraft = ""
    @State private var labelDraft = ""
    @State private var flashLinkDraft = ""
    @State private var flashLinkLabelDraft = ""

    var body: some View {
        VStack(spacing: 0) {
            sheetHeader
            Rectangle().fill(FlashStyle.strokeDivider).frame(height: SparksMetrics.dividerWidth)
            ScrollView {
                VStack(alignment: .leading, spacing: SparksMetrics.spaceL) {
                    if let notice = model.remoteNotice, !notice.isEmpty {
                        statusBanner(notice, tint: FlashStyle.accentText)
                    }
                    if let err = model.controller.errorText, !err.isEmpty {
                        statusBanner(err, tint: FlashStyle.statusDanger)
                    }
                    if !model.controller.pendingPairApprovals.isEmpty {
                        incomingSasSection
                    }
                    hostSection
                    clientLinkSection
                    pairedMachinesSection
                }
                .padding(SparksMetrics.spaceXL)
            }
        }
        .frame(width: SparksMetrics.machinesSheetWidth, height: SparksMetrics.machinesSheetHeight)
        .onAppear {
            model.refreshHostStatus()
            for env in model.controller.outboundEnvironments where model.remoteProjectsByEnv[env.id] == nil {
                model.loadRemoteMetadata(for: env.id)
            }
        }
        .onDisappear {
            model.cancelSasPairing()
            model.generatedFlashLink = nil
        }
    }

    private var sheetHeader: some View {
        HStack(spacing: SparksMetrics.spaceS) {
            Image(systemName: "network")
                .font(SparksMetrics.titleFont)
                .foregroundStyle(FlashStyle.accentText)
            VStack(alignment: .leading, spacing: SparksMetrics.spaceTiny) {
                Text("Remote Machines & Pairing")
                    .font(SparksMetrics.titleFont)
                Text("End-to-end encrypted multi-machine Flash Sparks over Tailscale Serve, tunnels, or LAN.")
                    .font(SparksMetrics.captionFont)
                    .foregroundStyle(FlashStyle.textSecondary)
            }
            Spacer(minLength: 0)
            if model.isRemoteBusy {
                ProgressView()
                    .frame(width: SparksMetrics.emblemSize, height: SparksMetrics.emblemSize)
            }
            Button("Done") { dismiss() }
                .buttonStyle(.borderedProminent)
        }
        .padding(.horizontal, SparksMetrics.spaceXL)
        .padding(.vertical, SparksMetrics.spaceM)
    }

    // MARK: Incoming Visual SAS Approval Requests (Host Side)

    private var incomingSasSection: some View {
        VStack(alignment: .leading, spacing: SparksMetrics.spaceS) {
            Text("Incoming Pairing Requests")
                .font(SparksMetrics.subtitleFont)
                .foregroundStyle(FlashStyle.statusWarning)
            ForEach(model.controller.pendingPairApprovals) { req in
                VStack(alignment: .leading, spacing: SparksMetrics.spaceS) {
                    HStack(spacing: SparksMetrics.spaceS) {
                        Image(systemName: "checkmark.shield.fill")
                            .foregroundStyle(FlashStyle.statusWarning)
                        Text("\(req.clientName) (\(req.clientOs))")
                            .font(SparksMetrics.subtitleFont)
                        Spacer(minLength: 0)
                        Text("Compare code on both screens")
                            .font(SparksMetrics.microFont)
                            .foregroundStyle(FlashStyle.textSecondary)
                    }
                    HStack(spacing: SparksMetrics.spaceM) {
                        Text(req.sasCode)
                            .font(SparksMetrics.sasCodeFont)
                            .foregroundStyle(FlashStyle.textPrimary)
                            .textSelection(.enabled)
                        Spacer(minLength: 0)
                        Button("Reject", role: .destructive) {
                            _ = model.controller.envPairReject(pairId: req.pairId)
                            model.refreshHostStatus()
                        }
                        Button("Approve Link") {
                            _ = model.controller.envPairApprove(pairId: req.pairId)
                            model.refreshHostStatus()
                        }
                        .buttonStyle(.borderedProminent)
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
                            SparksMetrics.badgeBorder(FlashStyle.statusWarning),
                            lineWidth: SparksMetrics.dividerWidth
                        )
                )
            }
        }
    }

    // MARK: Host Mode (Share This Mac)

    private var hostSection: some View {
        VStack(alignment: .leading, spacing: SparksMetrics.spaceS) {
            HStack(spacing: SparksMetrics.spaceS) {
                Circle()
                    .fill(model.controller.remoteHostRunning ? FlashStyle.statusSuccess : FlashStyle.textTertiary)
                    .frame(width: SparksMetrics.statusDotSize, height: SparksMetrics.statusDotSize)
                Text("Share This Mac (Host Daemon)")
                    .font(SparksMetrics.subtitleFont)
                Spacer(minLength: 0)
                Button(model.controller.remoteHostRunning ? "Stop Host" : "Start Host") {
                    model.toggleHostDaemon()
                }
            }

            if let host = model.hostStatus {
                HStack(spacing: SparksMetrics.spaceM) {
                    if let loopback = host.loopbackUrl {
                        Text("Loopback: \(loopback)")
                            .font(SparksMetrics.monoBadgeFont)
                            .foregroundStyle(FlashStyle.textSecondary)
                            .textSelection(.enabled)
                    }
                    if let fp = host.fingerprintHex, !fp.isEmpty {
                        Text("FP: \(String(fp.prefix(SparksMetrics.fingerprintPrefixLength)))")
                            .font(SparksMetrics.monoBadgeFont)
                            .foregroundStyle(FlashStyle.textTertiary)
                            .textSelection(.enabled)
                    }
                    Spacer(minLength: 0)
                    Text("Ceiling: \(host.remotePolicyCeiling)")
                        .font(SparksMetrics.microFont)
                        .foregroundStyle(FlashStyle.textSecondary)
                }
            }

            // Tailscale Serve + Pairing Actions
            HStack(spacing: SparksMetrics.spaceS) {
                if let tsUrl = model.controller.tailscaleServeUrl, !tsUrl.isEmpty {
                    Text(tsUrl)
                        .font(SparksMetrics.monoBadgeFont)
                        .foregroundStyle(FlashStyle.statusSuccess)
                        .lineLimit(SparksMetrics.singleLine)
                        .truncationMode(.middle)
                        .textSelection(.enabled)
                    Button("Copy URL") { copyToPasteboard(tsUrl) }
                    Button("Disable Tailscale Serve") { model.disableTailscaleServe() }
                        .disabled(model.isRemoteBusy)
                } else {
                    Button("Enable Private Tailscale Serve") { model.enableTailscaleServe() }
                        .disabled(model.isRemoteBusy)
                }
                Spacer(minLength: 0)
            }

            HStack(spacing: SparksMetrics.spaceS) {
                Button("Open Pairing Window (120s)") {
                    model.openPairingWindow()
                }
                Button("Generate flash-link:// (5m)") {
                    model.generateOnePasteFlashLink()
                }
                Spacer(minLength: 0)
            }

            if let link = model.generatedFlashLink {
                VStack(alignment: .leading, spacing: SparksMetrics.spaceXS) {
                    HStack(spacing: SparksMetrics.spaceS) {
                        Text("Single-use pairing link (expires in 5 minutes)")
                            .font(SparksMetrics.microFont)
                            .foregroundStyle(FlashStyle.statusWarning)
                        Spacer(minLength: 0)
                        Button("Copy Link") { copyToPasteboard(link.flashLink, concealed: true) }
                            .buttonStyle(.borderedProminent)
                    }
                    Text(link.flashLink)
                        .font(SparksMetrics.monoBadgeFont)
                        .foregroundStyle(FlashStyle.textSecondary)
                        .lineLimit(SparksMetrics.twoLines)
                        .textSelection(.enabled)
                }
                .padding(SparksMetrics.spaceS)
                .background(
                    RoundedRectangle(cornerRadius: SparksMetrics.controlRadius, style: .continuous)
                        .fill(SparksMetrics.codeWellFill(dark: isDark))
                )
            }

            if !model.controller.localProjects.isEmpty {
                DisclosureGroup("Remote Project Exposure (\(model.controller.localProjects.count))") {
                    VStack(alignment: .leading, spacing: SparksMetrics.spaceXS) {
                        ForEach(model.controller.localProjects) { project in
                            HStack(spacing: SparksMetrics.spaceS) {
                                Text(project.name)
                                    .font(SparksMetrics.captionFont)
                                Spacer(minLength: 0)
                                Toggle(
                                    "",
                                    isOn: Binding(
                                        get: { project.isRemoteExposed },
                                        set: { exposed in
                                            _ = model.controller.updateProject(
                                                id: project.id, remoteExposed: exposed)
                                        }
                                    )
                                )
                                .labelsHidden()
                            }
                        }
                    }
                    .padding(.top, SparksMetrics.spaceXS)
                }
                .font(SparksMetrics.captionFont)
                .foregroundStyle(FlashStyle.textSecondary)
            }
        }
        .padding(SparksMetrics.spaceM)
        .background(cardBackground)
        .overlay(cardStroke)
    }

    // MARK: Client Mode (Link Another Machine)

    private var clientLinkSection: some View {
        VStack(alignment: .leading, spacing: SparksMetrics.spaceS) {
            HStack(spacing: SparksMetrics.spaceS) {
                Text("Link Another Machine")
                    .font(SparksMetrics.subtitleFont)
                Spacer(minLength: 0)
                Button("Probe Tailscale Peers") {
                    model.probeTailscale()
                }
                .disabled(model.isRemoteBusy)
            }

            if let ts = model.tailscaleStatus {
                if !ts.cliFound {
                    Text("Tailscale CLI not detected. You can still pair via Cloudflare Tunnel or custom HTTPS URL.")
                        .font(SparksMetrics.captionFont)
                        .foregroundStyle(FlashStyle.textTertiary)
                } else if !ts.running {
                    Text("Tailscale is installed but not currently connected.")
                        .font(SparksMetrics.captionFont)
                        .foregroundStyle(FlashStyle.statusWarning)
                } else if ts.peers.isEmpty {
                    Text("No other Tailscale peers discovered on your tailnet.")
                        .font(SparksMetrics.captionFont)
                        .foregroundStyle(FlashStyle.textTertiary)
                } else {
                    VStack(alignment: .leading, spacing: SparksMetrics.spaceXS) {
                        ForEach(ts.peers) { peer in
                            HStack(spacing: SparksMetrics.spaceS) {
                                Circle()
                                    .fill(peer.online ? FlashStyle.statusSuccess : FlashStyle.textTertiary)
                                    .frame(width: SparksMetrics.statusDotSize, height: SparksMetrics.statusDotSize)
                                Text(peer.hostname)
                                    .font(SparksMetrics.captionFont)
                                Text(peer.os)
                                    .font(SparksMetrics.microFont)
                                    .foregroundStyle(FlashStyle.textTertiary)
                                Spacer(minLength: 0)
                                if let ep = peer.suggestedEndpoint(
                                    tailscalePort: model.controller.state?.settings.remoteTailscalePort ?? 18443)
                                {
                                    Button("Use") {
                                        endpointDraft = ep
                                        if labelDraft.isEmpty { labelDraft = peer.hostname }
                                    }
                                    .font(SparksMetrics.captionFont)
                                }
                            }
                        }
                    }
                    .padding(SparksMetrics.spaceS)
                    .background(
                        RoundedRectangle(cornerRadius: SparksMetrics.controlRadius, style: .continuous)
                            .fill(SparksMetrics.codeWellFill(dark: isDark))
                    )
                }
            }

            // Interactive Visual SAS Pairing
            VStack(alignment: .leading, spacing: SparksMetrics.spaceXS) {
                Text("Interactive Visual Verification (Recommended)")
                    .font(SparksMetrics.captionFont)
                    .foregroundStyle(FlashStyle.textSecondary)
                HStack(spacing: SparksMetrics.spaceS) {
                    TextField("https://windows-pc.tailnet.ts.net:18443", text: $endpointDraft)
                        .textFieldStyle(.roundedBorder)
                        .font(SparksMetrics.monoFont)
                    TextField("Label (optional)", text: $labelDraft)
                        .textFieldStyle(.roundedBorder)
                        .frame(width: SparksMetrics.compactPickerWidth)
                    Button("Pair") {
                        model.startSasPairing(
                            endpointUrl: endpointDraft,
                            label: labelDraft.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
                                ? nil : labelDraft
                        )
                    }
                    .buttonStyle(.borderedProminent)
                    .disabled(
                        model.isRemoteBusy
                            || endpointDraft.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
                    )
                }

                if let activeSas = model.activeSasPair {
                    HStack(spacing: SparksMetrics.spaceM) {
                        VStack(alignment: .leading, spacing: SparksMetrics.spaceTiny) {
                            Text("Verify code on \(activeSas.hostName) (\(activeSas.hostOs)) and click Approve Link:")
                                .font(SparksMetrics.captionFont)
                                .foregroundStyle(FlashStyle.textSecondary)
                            Text(activeSas.sasCode)
                                .font(SparksMetrics.sasCodeFont)
                                .foregroundStyle(FlashStyle.accentText)
                        }
                        Spacer(minLength: 0)
                        ProgressView()
                            .frame(width: SparksMetrics.emblemSize, height: SparksMetrics.emblemSize)
                        Button("Cancel") { model.cancelSasPairing() }
                    }
                    .padding(SparksMetrics.spaceM)
                    .background(
                        RoundedRectangle(cornerRadius: SparksMetrics.controlRadius, style: .continuous)
                            .fill(SparksMetrics.badgeFill(FlashStyle.accentText))
                    )
                }
            }

            Divider().overlay(FlashStyle.strokeDivider)

            // One-Paste flash-link:// Pairing
            VStack(alignment: .leading, spacing: SparksMetrics.spaceXS) {
                Text("Or Paste One-Time flash-link:// URI")
                    .font(SparksMetrics.captionFont)
                    .foregroundStyle(FlashStyle.textSecondary)
                HStack(spacing: SparksMetrics.spaceS) {
                    SecureField("flash-link://pair/v1?ep=...&fp=...#...", text: $flashLinkDraft)
                        .textFieldStyle(.roundedBorder)
                        .font(SparksMetrics.monoFont)
                    TextField("Label (optional)", text: $flashLinkLabelDraft)
                        .textFieldStyle(.roundedBorder)
                        .frame(width: SparksMetrics.compactPickerWidth)
                    Button("Link") {
                        let uri = flashLinkDraft
                        let lbl = flashLinkLabelDraft.trimmingCharacters(in: .whitespacesAndNewlines)
                        flashLinkDraft = ""
                        flashLinkLabelDraft = ""
                        model.pairWithFlashLink(uri: uri, label: lbl.isEmpty ? nil : lbl)
                    }
                    .disabled(
                        model.isRemoteBusy
                            || flashLinkDraft.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
                    )
                }
            }
        }
        .padding(SparksMetrics.spaceM)
        .background(cardBackground)
        .overlay(cardStroke)
    }

    // MARK: Paired Machines List

    private var pairedMachinesSection: some View {
        VStack(alignment: .leading, spacing: SparksMetrics.spaceS) {
            Text("Paired Machines (\(model.controller.environments.count))")
                .font(SparksMetrics.subtitleFont)

            if model.controller.environments.isEmpty {
                Text("No remote machines paired yet.")
                    .font(SparksMetrics.captionFont)
                    .foregroundStyle(FlashStyle.textTertiary)
            } else {
                ForEach(model.controller.environments) { env in
                    pairedMachineCard(env)
                }
            }
        }
    }

    private func pairedMachineCard(_ env: SparksEnvironment) -> some View {
        VStack(alignment: .leading, spacing: SparksMetrics.spaceS) {
            HStack(spacing: SparksMetrics.spaceS) {
                Circle()
                    .fill(env.isOnline ? FlashStyle.statusSuccess : FlashStyle.textTertiary)
                    .frame(width: SparksMetrics.statusDotSize, height: SparksMetrics.statusDotSize)
                Text(env.label)
                    .font(SparksMetrics.subtitleFont)
                Text("\(env.os) \u{00B7} \(env.isOutboundReachable ? env.transport : "inbound client")")
                    .font(SparksMetrics.microFont)
                    .foregroundStyle(FlashStyle.textSecondary)
                Spacer(minLength: 0)
                if env.isOutboundReachable {
                    if let ping = model.pingResultsByEnv[env.id] {
                        Text(ping.ok ? "\(ping.latencyMs) ms" : "Offline")
                            .font(SparksMetrics.monoBadgeFont)
                            .foregroundStyle(ping.ok ? FlashStyle.statusSuccess : FlashStyle.statusDanger)
                    }
                    Button("Ping") { model.pingEnvironment(env.id) }
                        .font(SparksMetrics.captionFont)
                    Button("Sync") { model.syncRemoteSessions(for: env.id, userInitiated: true) }
                        .font(SparksMetrics.captionFont)
                }
                Button("Unlink", role: .destructive) {
                    model.unlinkEnvironment(env.id)
                }
                .font(SparksMetrics.captionFont)
            }

            HStack(spacing: SparksMetrics.spaceM) {
                Text(env.isOutboundReachable ? env.endpointUrl : "Connected inbound to this Mac")
                    .font(SparksMetrics.monoBadgeFont)
                    .foregroundStyle(FlashStyle.textSecondary)
                    .lineLimit(SparksMetrics.singleLine)
                    .truncationMode(.middle)
                Spacer(minLength: 0)
                Text("FP: \(env.fingerprintShort)")
                    .font(SparksMetrics.monoBadgeFont)
                    .foregroundStyle(FlashStyle.textTertiary)
            }

            Toggle(
                "Share All Local Sessions (T3 Connect)",
                isOn: Binding(
                    get: { env.shareLocalSessions },
                    set: { next in
                        model.updateEnvironment(env.id, shareLocalSessions: next)
                    }
                )
            )
            .font(SparksMetrics.captionFont)

            if env.isOutboundReachable {
                if let caps = model.remoteCapabilitiesByEnv[env.id] {
                    Text(
                        caps.shareLocalSessions
                            ? "T3 Connect Sync active on \(env.label) \u{00B7} \(caps.sharedThreadCount) session(s)"
                            : "\(env.label) shares delegated threads only (enable Share All Local Sessions on \(env.label) for full sync)"
                    )
                    .font(SparksMetrics.microFont)
                    .foregroundStyle(caps.shareLocalSessions ? FlashStyle.statusSuccess : FlashStyle.textTertiary)
                }
                HStack(spacing: SparksMetrics.spaceM) {
                    Menu {
                        ForEach(remotePolicyChoices, id: \.0) { id, label in
                            Button(label) {
                                model.updateEnvironment(env.id, remoteMaxPolicy: id)
                            }
                        }
                    } label: {
                        Text("Policy Cap: \(policyLabel(env.remoteMaxPolicy))")
                            .font(SparksMetrics.captionFont)
                    }
                    .menuStyle(.borderlessButton)

                    Toggle(
                        "Auto-connect SSE",
                        isOn: Binding(
                            get: { env.autoConnect },
                            set: { next in
                                model.updateEnvironment(env.id, autoConnect: next)
                            }
                        )
                    )
                    .font(SparksMetrics.captionFont)

                    Spacer(minLength: 0)
                }

                // Explicit Project Link for active local project
                if let localProject = model.activeProject {
                    let remoteProjects = model.remoteProjectsByEnv[env.id] ?? []
                    let currentLink = model.controller.linkedRemoteProjectId(
                        localProjectId: localProject.id, environmentId: env.id)
                    HStack(spacing: SparksMetrics.spaceS) {
                        Text("Link \"\(localProject.name)\" \u{2192}")
                            .font(SparksMetrics.captionFont)
                            .foregroundStyle(FlashStyle.textSecondary)
                        Menu {
                            Button("Auto-match by git remote") {
                                _ = model.controller.projectLinkRemote(
                                    localProjectId: localProject.id, environmentId: env.id, remove: true)
                            }
                            Divider()
                            ForEach(remoteProjects) { rp in
                                Button("\(rp.name) (\(rp.defaultBranch))") {
                                    _ = model.controller.projectLinkRemote(
                                        localProjectId: localProject.id,
                                        environmentId: env.id,
                                        remoteProjectId: rp.id
                                    )
                                }
                            }
                        } label: {
                            let linkedName =
                                remoteProjects.first { $0.id == currentLink }?.name
                                ?? (currentLink ?? "Auto-match")
                            Text(linkedName)
                                .font(SparksMetrics.captionFont)
                                .foregroundStyle(FlashStyle.accentText)
                        }
                        .menuStyle(.borderlessButton)
                        Spacer(minLength: 0)
                        Button("Reload Projects") {
                            model.loadRemoteMetadata(for: env.id, userInitiated: true)
                        }
                        .font(SparksMetrics.microFont)
                    }
                }
            }
        }
        .padding(SparksMetrics.spaceM)
        .background(cardBackground)
        .overlay(cardStroke)
    }

    // MARK: Styling & Helpers

    private var cardBackground: some View {
        RoundedRectangle(cornerRadius: SparksMetrics.cardRadius, style: .continuous)
            .fill(SparksMetrics.cardFill(dark: isDark))
    }

    private var cardStroke: some View {
        RoundedRectangle(cornerRadius: SparksMetrics.cardRadius, style: .continuous)
            .strokeBorder(SparksMetrics.cardBorder(dark: isDark), lineWidth: SparksMetrics.dividerWidth)
    }

    private func statusBanner(_ message: String, tint: Color) -> some View {
        Text(message)
            .font(SparksMetrics.captionFont)
            .foregroundStyle(tint)
            .frame(maxWidth: .infinity, alignment: .leading)
            .padding(SparksMetrics.spaceS)
            .background(
                RoundedRectangle(cornerRadius: SparksMetrics.controlRadius, style: .continuous)
                    .fill(SparksMetrics.badgeFill(tint))
            )
    }

    private func copyToPasteboard(_ text: String, concealed: Bool = false) {
        if concealed {
            BackupSyncSettingsModel.liveCopyConcealed(text)
            model.remoteNotice = "Copied transiently (skipped clipboard history)"
            return
        }
        NSPasteboard.general.clearContents()
        NSPasteboard.general.setString(text, forType: .string)
        model.remoteNotice = "Copied to clipboard"
    }

    private var remotePolicyChoices: [(String, String)] {
        [
            ("read_only", "Read-Only"),
            ("ask_on_write", "Ask on Write"),
            ("workspace_auto", "Workspace Auto"),
            ("full_access", "Full Access"),
        ]
    }

    private func policyLabel(_ id: String) -> String {
        remotePolicyChoices.first { $0.0 == id }?.1 ?? id
    }
}

/// Modal sheet to hand off the active local thread to a paired remote machine.
struct SparksHandoffSheet: View {
    @Bindable var model: SparksWorkspaceModel
    @Environment(\.dismiss) private var dismiss

    @State private var targetEnvId = ""
    @State private var selectedRemoteProjectId = ""
    @State private var includePatch = true
    @State private var promptDraft = ""

    var body: some View {
        VStack(alignment: .leading, spacing: SparksMetrics.spaceM) {
            Text("Hand Off Thread to Remote Machine")
                .font(SparksMetrics.titleFont)
            Text(
                "Archives this local thread as read-only and continues seamlessly inside an isolated git worktree on the target machine."
            )
            .font(SparksMetrics.captionFont)
            .foregroundStyle(FlashStyle.textSecondary)

            Picker("Target Machine", selection: $targetEnvId) {
                ForEach(model.controller.outboundEnvironments) { env in
                    Text("\(env.label) (\(env.os))").tag(env.id)
                }
            }
            .onChange(of: targetEnvId) { _, nextEnv in
                if !nextEnv.isEmpty {
                    model.loadRemoteMetadata(for: nextEnv)
                }
                selectedRemoteProjectId = ""
            }

            if let remoteProjects = model.remoteProjectsByEnv[targetEnvId], !remoteProjects.isEmpty {
                Picker("Remote Project", selection: $selectedRemoteProjectId) {
                    Text("Auto-match by git remote").tag("")
                    ForEach(remoteProjects) { proj in
                        Text("\(proj.name) (\(proj.defaultBranch))").tag(proj.id)
                    }
                }
            }

            Toggle("Transfer uncommitted git diff patch", isOn: $includePatch)

            VStack(alignment: .leading, spacing: SparksMetrics.spaceXS) {
                Text("Optional Next Instruction (starts immediately on target)")
                    .font(SparksMetrics.captionFont)
                    .foregroundStyle(FlashStyle.textSecondary)
                TextEditor(text: $promptDraft)
                    .font(SparksMetrics.bodyFont)
                    .frame(height: SparksMetrics.handoffPromptHeight)
            }

            if let err = model.controller.errorText, !err.isEmpty {
                Text(err)
                    .font(SparksMetrics.captionFont)
                    .foregroundStyle(FlashStyle.statusDanger)
            }

            HStack(spacing: SparksMetrics.spaceS) {
                if model.isRemoteBusy {
                    ProgressView()
                        .frame(width: SparksMetrics.emblemSize, height: SparksMetrics.emblemSize)
                }
                Spacer(minLength: 0)
                Button("Cancel") { dismiss() }
                Button("Hand Off") {
                    model.handoffActiveThread(
                        to: targetEnvId,
                        remoteProjectId: selectedRemoteProjectId.isEmpty ? nil : selectedRemoteProjectId,
                        includePatch: includePatch,
                        prompt: promptDraft
                    )
                }
                .buttonStyle(.borderedProminent)
                .disabled(targetEnvId.isEmpty || model.isRemoteBusy)
            }
        }
        .padding(SparksMetrics.spaceXL)
        .frame(width: SparksMetrics.handoffSheetWidth)
        .onAppear {
            if targetEnvId.isEmpty, let first = model.controller.outboundEnvironments.first {
                targetEnvId = first.id
                model.loadRemoteMetadata(for: first.id)
            }
        }
    }
}
