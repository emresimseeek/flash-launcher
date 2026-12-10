import FlashCore
import Foundation

extension AppHostServices {
    /// Builds the process's `AppHostServices` from launch arguments.
    ///
    /// Normal launches use the file-based login keychain (`app.flashlauncher.flash`). Timing-mode
    /// launches default to `MemorySecretStore` so UI tests never touch the login keychain unless
    /// `--secret-store keychain-test` explicitly selects the `.test` service.
    public static func fromLaunchArguments(_ args: [String]) -> AppHostServices {
        let isTiming = args.contains("--timing-file")
        if isTiming {
            let mode = flagValue("--secret-store", in: args) ?? "memory"
            if mode == "keychain-test" {
                return AppHostServices(secrets: KeychainSecretStore(service: KeychainSecretStore.testService))
            }
            return AppHostServices(secrets: MemorySecretStore())
        }
        return AppHostServices(secrets: KeychainSecretStore(service: KeychainSecretStore.defaultService))
    }

    static func flagValue(_ flag: String, in args: [String]) -> String? {
        guard let idx = args.firstIndex(of: flag), idx + 1 < args.count else { return nil }
        return args[idx + 1]
    }
}

extension AppDelegate {
    /// Applies timing-mode cloud flags (`--cloud-origin`, `--probe-host-services`) and syncs initial
    /// account attention state after the core starts.
    func startAccount() {
        guard let core else { return }
        if probe.isEnabled {
            let args = services.arguments
            if let origin = AppHostServices.flagValue("--cloud-origin", in: args), !origin.isEmpty {
                try? core.setSetting("core.developer_mode", "true")
                try? core.setSetting("cloud.origin", SettingsModel.tomlString(origin))
            }
            if args.contains("--probe-host-services") {
                runHostServicesRoundtripProbe(core: core)
            }
        }
        syncAccountAttention()
    }

    /// Handles `FlashEvent.accountChanged(notices:)` from the core.
    func handleAccountChanged(notices: AccountNotices) {
        if let settings = settingsModel {
            settings.account.handleAccountChanged(notices: notices)
            settings.accountChanged()
            model.accountNeedsAttention = settings.account.needsAttention
        } else {
            syncAccountAttention()
            postAccountNoticesIfNeeded(notices)
        }
        writeHostCountsProbeLine()
    }

    /// Handles `FlashEvent.syncChanged` from the core.
    func handleSyncChanged() {
        settingsModel?.account.handleSyncChanged()
    }

    /// Writes `host secret_reads=<n> secret_writes=<n> proxy_reads=<n>` in timing mode.
    func writeHostCountsProbeLine() {
        guard probe.isEnabled, let counts = services.hostServices?.counts else { return }
        probe.write(
            "host secret_reads=\(counts.secretReads) secret_writes=\(counts.secretWrites) proxy_reads=\(counts.proxyReads)"
        )
    }

    private func syncAccountAttention() {
        guard let rec = try? core?.account() else {
            model.accountNeedsAttention = false
            return
        }
        model.accountNeedsAttention =
            rec.flags.contains(.recoveryWaiting) || rec.flags.contains(.recoveryDue)
    }

    private func postAccountNoticesIfNeeded(_ notices: AccountNotices) {
        if notices.contains(.recoveryWaiting) {
            notifier?.postIfAuthorized(
                title: "Two-factor recovery started",
                body:
                    "Someone started turning off two-factor sign-in for your Flash account. Open Flash to see what to do.",
                onFallback: {}
            )
        }
        if notices.contains(.recoveryDue) {
            notifier?.postIfAuthorized(
                title: "Two-factor recovery can now be finished",
                body: "If this wasn't you, cancel it on the website now.",
                onFallback: {}
            )
        }
    }

    private func runHostServicesRoundtripProbe(core: CoreClient) {
        let probe = self.probe
        // Never call `testHostServicesRoundtrip` on the main thread (SecItem blocks).
        DispatchQueue.global(qos: .utility).async {
            do {
                try core.testHostServicesRoundtrip()
                DispatchQueue.main.async {
                    probe.write("host_roundtrip ok")
                }
            } catch let error as FlashError {
                let kind = error.kind
                DispatchQueue.main.async {
                    probe.write("host_roundtrip failed \(kind)")
                }
            } catch {
                DispatchQueue.main.async {
                    probe.write("host_roundtrip failed unknown")
                }
            }
        }
    }
}
