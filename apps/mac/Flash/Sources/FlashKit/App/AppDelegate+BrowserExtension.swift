import AppKit
import FlashCore
import Foundation

extension AppDelegate {
    /// `.browserBridgeChanged`: refreshes the open Settings > Browser Extension page when bridge
    /// connections, manifests, or Focus rules change.
    func browserBridgeCoreChanged() {
        settingsModel?.browserExtension.reloadState()
    }

    /// Routes all 5 built-in `browser_*` launcher commands.
    func runBrowserExtensionCommand(_ name: String) {
        switch name {
        case "browser_settings":
            openSettings(.browserExtension)
        case "browser_copy_url":
            copyActiveBrowserTab(includeMarkdown: false)
        case "browser_copy_markdown":
            copyActiveBrowserTab(includeMarkdown: true)
        case "browser_ask_ai":
            openQuickAi(prompt: "\(AiContextTag.browser.rawValue) ", run: false)
        case "browser_install_host":
            installBrowserNativeHostFromCommand()
        default:
            break
        }
    }

    /// Copies either the active browser tab URL or its bounded sanitized Markdown to the clipboard.
    func copyActiveBrowserTab(includeMarkdown: Bool) {
        controller?.hide(.action)
        guard let core else {
            showBrowserHud("Flash Browser Extension is unavailable", isSuccess: false)
            return
        }
        guard let tab = BrowserExtensionBridge.activeTab(core: core, includeMarkdown: includeMarkdown),
            tab.ok, tab.available
        else {
            showBrowserHud("No active browser tab available", isSuccess: false)
            return
        }
        if includeMarkdown {
            guard let markdown = tab.markdown, !markdown.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty else {
                showBrowserHud("Active tab Markdown unavailable", isSuccess: false)
                return
            }
            services.pasteboard.copy(markdown)
            showBrowserHud("Copied active tab Markdown", isSuccess: true)
        } else {
            guard let url = tab.url, !url.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty else {
                showBrowserHud("No active browser tab URL available", isSuccess: false)
                return
            }
            services.pasteboard.copy(url)
            showBrowserHud("Copied active tab URL", isSuccess: true)
        }
    }

    /// Installs Native Messaging host manifests for all detected browsers using the bundled
    /// `Contents/Helpers/flash` binary when present, or opens Settings > Browser Extension when
    /// no browsers were installed or manual configuration is needed.
    func installBrowserNativeHostFromCommand() {
        controller?.hide(.action)
        guard let core else {
            openSettings(.browserExtension)
            return
        }
        let flashBinPath = BrowserExtensionBridge.bundledFlashBinaryPath()
        do {
            guard let reply = try BrowserExtensionBridge.installHost(core: core, flashBinPath: flashBinPath),
                reply.ok
            else {
                openSettings(.browserExtension)
                showToolStatus("Could not install browser native host")
                return
            }
            settingsModel?.browserExtension.reloadState()
            if reply.installed.isEmpty {
                openSettings(.browserExtension)
                showToolStatus("No supported browsers detected for automatic host install")
            } else {
                let count = reply.installed.count
                let label = count == 1 ? "1 browser" : "\(count) browsers"
                showBrowserHud("Installed native host for \(label)", isSuccess: true)
            }
        } catch {
            services.log.write(.error, "browser native host install failed: \(error.kind)")
            openSettings(.browserExtension)
            showToolStatus("Browser native host install failed")
        }
    }

    private func showBrowserHud(_ message: String, isSuccess: Bool) {
        if let controller {
            controller.handlePluginToast(
                PluginToastEvent(
                    plugin: "native.browser",
                    style: isSuccess ? .success : .failure,
                    isHud: true,
                    title: message,
                    icon: isSuccess ? "check" : "exclamation"
                ))
        } else {
            showToolStatus(message)
        }
    }
}
