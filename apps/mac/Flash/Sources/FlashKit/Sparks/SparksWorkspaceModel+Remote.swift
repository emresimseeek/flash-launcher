import Foundation

/// Phase 2 remote host, Tailscale Serve, pairing, metadata, and handoff actions on
/// [`SparksWorkspaceModel`]. All network/subprocess work runs via `SparksController.sendAsync` so
/// `@MainActor` stays responsive.
extension SparksWorkspaceModel {
    public var selectedEnvironmentLabel: String {
        controller.environmentLabel(for: selectedEnvironmentId)
    }

    public func selectEnvironment(_ envId: String) {
        if envId != "local", controller.environment(for: envId)?.isOutboundReachable != true {
            selectedEnvironmentId = "local"
            return
        }
        selectedEnvironmentId = envId
        if envId != "local" {
            metadataAttemptedEnvs.remove(envId)
            loadRemoteMetadata(for: envId, userInitiated: true)
            syncRemoteSessions(for: envId, userInitiated: false)
        }
    }

    public func syncRemoteSessions(for envId: String, userInitiated: Bool = false) {
        guard envId != "local",
            controller.environment(for: envId)?.isOutboundReachable == true,
            !syncingSessionsEnvs.contains(envId)
        else { return }
        syncingSessionsEnvs.insert(envId)
        if userInitiated { beginRemoteBusy() }
        Task { @MainActor [weak self] in
            guard let self else { return }
            defer {
                self.syncingSessionsEnvs.remove(envId)
                if userInitiated { self.endRemoteBusy() }
            }
            if let res = await self.controller.envSyncSessionsAsync(
                environmentId: envId, suppressError: !userInitiated),
                userInitiated
            {
                let label = self.controller.environmentLabel(for: envId)
                self.remoteNotice =
                    res.shareLocalSessions
                    ? "Synced \(res.syncedThreads) session(s) from \(label)"
                    : "\(label) has session sharing off (\(res.syncedThreads) delegated)"
            }
            self.loadRemoteMetadata(for: envId, userInitiated: false)
        }
    }

    public func createThreadOnRemote(
        environmentId: String,
        remoteProjectId: String,
        remoteProjectName: String
    ) {
        guard !isRemoteBusy else { return }
        beginRemoteBusy()
        Task { @MainActor [weak self] in
            guard let self else { return }
            let created = await self.controller.createThreadAsync(
                environmentId: environmentId,
                remoteProjectId: remoteProjectId,
                remoteProjectName: remoteProjectName
            )
            self.endRemoteBusy()
            if let created {
                self.sidebarTab = .threads
                self.selectThread(created.id)
            }
        }
    }

    public func refreshHostStatus() {
        hostStatus = controller.envHostStatus()
    }

    public func toggleHostDaemon() {
        if controller.remoteHostRunning {
            beginRemoteBusy()
            generatedFlashLink = nil
            pairingWindowExpiresAtMs = nil
            Task { @MainActor [weak self] in
                guard let self else { return }
                self.hostStatus = await self.controller.envHostStopAsync()
                self.remoteNotice = "Stopped local remote host daemon"
                self.endRemoteBusy()
            }
        } else {
            hostStatus = controller.envHostStart()
            remoteNotice = hostStatus?.running == true ? "Started loopback remote host daemon" : nil
        }
    }

    public func probeTailscale() {
        beginRemoteBusy()
        remoteNotice = nil
        Task { @MainActor [weak self] in
            guard let self else { return }
            self.tailscaleStatus = await self.controller.envTailscaleProbeAsync()
            self.endRemoteBusy()
        }
    }

    public func enableTailscaleServe() {
        beginRemoteBusy()
        remoteNotice = nil
        Task { @MainActor [weak self] in
            guard let self else { return }
            if let info = await self.controller.envTailscaleServeEnableAsync() {
                self.remoteNotice = "Tailscale Serve active at \(info.httpsUrl)"
            }
            self.hostStatus = self.controller.envHostStatus()
            self.endRemoteBusy()
        }
    }

    public func disableTailscaleServe() {
        beginRemoteBusy()
        remoteNotice = nil
        Task { @MainActor [weak self] in
            guard let self else { return }
            _ = await self.controller.envTailscaleServeDisableAsync()
            self.hostStatus = self.controller.envHostStatus()
            self.remoteNotice = "Disabled Tailscale Serve"
            self.endRemoteBusy()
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
        beginRemoteBusy()
        remoteNotice = nil
        sasPollTask = Task { @MainActor [weak self] in
            guard let self else { return }
            let started = await self.controller.envPairBeginAsync(endpointUrl: ep, label: label)
            self.endRemoteBusy()
            guard !Task.isCancelled, let started else { return }
            self.activeSasPair = started
            await self.pollSasUntilTerminal(pairId: started.pairId)
        }
    }

    private func pollSasUntilTerminal(pairId: String) async {
        for _ in 0..<SparksMetrics.maxSasPollAttempts {
            try? await Task.sleep(nanoseconds: SparksMetrics.sasPollIntervalNanoseconds)
            guard !Task.isCancelled, activeSasPair?.pairId == pairId else { return }
            let poll = await controller.envPairPollAsync(pairId: pairId)
            guard !Task.isCancelled, activeSasPair?.pairId == pairId else { return }
            guard let poll else { continue }
            if poll.state == "approved" {
                activeSasPair = nil
                remoteNotice = poll.environment.map { "Paired with \($0.label)" } ?? "Machine paired"
                if let envId = poll.environment?.id {
                    loadRemoteMetadata(for: envId)
                    syncRemoteSessions(for: envId)
                }
                return
            }
            if poll.state == "rejected" || poll.state == "expired" {
                activeSasPair = nil
                remoteNotice = "Pairing \(poll.state)"
                return
            }
        }
        if !Task.isCancelled, activeSasPair?.pairId == pairId {
            activeSasPair = nil
            remoteNotice = "Pairing timed out"
        }
    }

    public func pairWithFlashLink(uri: String, label: String?) {
        let trimmed = uri.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return }
        beginRemoteBusy()
        remoteNotice = nil
        Task { @MainActor [weak self] in
            guard let self else { return }
            if let env = await self.controller.envPairLinkAsync(flashLink: trimmed, label: label) {
                self.remoteNotice = "Linked \(env.label)"
                self.loadRemoteMetadata(for: env.id)
                self.syncRemoteSessions(for: env.id)
            }
            self.endRemoteBusy()
        }
    }

    public func pingEnvironment(_ envId: String) {
        guard controller.environment(for: envId)?.isOutboundReachable == true else { return }
        Task { @MainActor [weak self] in
            guard let self else { return }
            let result = await self.controller.envPingAsync(environmentId: envId)
            guard self.controller.environment(for: envId) != nil, let result else { return }
            self.pingResultsByEnv[envId] = result
            if let caps = result.capabilities {
                self.remoteCapabilitiesByEnv[envId] = caps
            }
        }
    }

    public func loadRemoteMetadata(for envId: String, userInitiated: Bool = false) {
        guard envId != "local",
            controller.environment(for: envId)?.isOutboundReachable == true,
            !loadingMetadataEnvs.contains(envId)
        else { return }
        metadataAttemptedEnvs.insert(envId)
        loadingMetadataEnvs.insert(envId)
        let suppress = !userInitiated
        Task { @MainActor [weak self] in
            guard let self else { return }
            defer { self.loadingMetadataEnvs.remove(envId) }
            let caps = await self.controller.envCapabilitiesAsync(environmentId: envId, suppressError: suppress)
            guard self.controller.environment(for: envId) != nil else { return }
            if let caps { self.remoteCapabilitiesByEnv[envId] = caps }
            let projects = await self.controller.envProjectsListAsync(
                environmentId: envId, suppressError: suppress)
            guard self.controller.environment(for: envId) != nil else { return }
            if let projects { self.remoteProjectsByEnv[envId] = projects }
        }
    }

    public func updateEnvironment(
        _ envId: String,
        remoteMaxPolicy: String? = nil,
        autoConnect: Bool? = nil,
        shareLocalSessions: Bool? = nil
    ) {
        beginRemoteBusy()
        Task { @MainActor [weak self] in
            guard let self else { return }
            _ = await self.controller.envUpdateAsync(
                environmentId: envId,
                remoteMaxPolicy: remoteMaxPolicy,
                autoConnect: autoConnect,
                shareLocalSessions: shareLocalSessions
            )
            self.endRemoteBusy()
        }
    }

    public func unlinkEnvironment(_ envId: String) {
        if selectedEnvironmentId == envId {
            selectedEnvironmentId = "local"
        }
        if activeThread?.effectiveEnvironmentId == envId {
            selectThread(nil)
        }
        remoteCapabilitiesByEnv.removeValue(forKey: envId)
        remoteProjectsByEnv.removeValue(forKey: envId)
        pingResultsByEnv.removeValue(forKey: envId)
        metadataAttemptedEnvs.remove(envId)
        collapsedEnvironmentIds.remove(envId)
        beginRemoteBusy()
        Task { @MainActor [weak self] in
            guard let self else { return }
            if await self.controller.envUnlinkAsync(environmentId: envId) {
                self.remoteCapabilitiesByEnv.removeValue(forKey: envId)
                self.remoteProjectsByEnv.removeValue(forKey: envId)
                self.pingResultsByEnv.removeValue(forKey: envId)
                if self.selectedEnvironmentId == envId { self.selectedEnvironmentId = "local" }
                self.hostStatus = self.controller.envHostStatus()
                self.remoteNotice = "Unlinked and revoked machine"
            }
            self.endRemoteBusy()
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
        beginRemoteBusy()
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
            self.endRemoteBusy()
            if let result {
                self.showingHandoffSheet = false
                self.selectThread(result.targetThread.id)
                self.loadRemoteMetadata(for: targetEnvId)
            }
        }
    }
}
