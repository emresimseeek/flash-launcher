import AppKit
import SwiftUI

/// Opt-in floating top-center Ambient Presence HUD pill (`agents.ambient_hud_enabled`).
///
/// Automatically hides itself whenever `presence.isIdle` so zero screen chrome or GPU work exists
/// while no Flash Sparks agents need attention.
@MainActor
public final class SparksPresenceHudController {
    private var panel: NSPanel?
    private var hosting: NSHostingView<SparksPresencePillView>?
    private var screenObserver: NSObjectProtocol?
    public var onOpenSparks: (@MainActor (_ threadId: String?) -> Void)?
    public var onQuickApprove: (@MainActor (_ approvalId: String, _ decision: String) -> Void)?

    public var isPanelCreated: Bool { panel != nil }

    public init() {}

    public func update(presence: SparksPresence?, enabled: Bool, remoteMachineLabel: String? = nil) {
        guard enabled, let presence, !presence.isIdle else {
            close()
            return
        }
        guard NSScreen.main ?? NSScreen.screens.first != nil else {
            close()
            return
        }
        let view = SparksPresencePillView(
            presence: presence,
            remoteMachineLabel: remoteMachineLabel,
            onOpen: { [weak self] in self?.onOpenSparks?(presence.primaryThreadId) },
            onApprove: { [weak self] aid, decision in self?.onQuickApprove?(aid, decision) }
        )
        if let hosting, let panel {
            hosting.rootView = view
            reposition(panel)
            if !panel.isVisible { panel.orderFrontRegardless() }
            return
        }
        let host = NSHostingView(rootView: view)
        let p = NSPanel(
            contentRect: NSRect(
                x: 0, y: 0, width: SparksMetrics.pillMinWidth, height: SparksMetrics.pillHeight),
            styleMask: [.borderless, .nonactivatingPanel],
            backing: .buffered,
            defer: false
        )
        p.isReleasedWhenClosed = false
        p.hidesOnDeactivate = false
        p.isFloatingPanel = true
        p.level = .statusBar
        p.backgroundColor = .clear
        p.isOpaque = false
        p.hasShadow = true
        p.collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary, .ignoresCycle]
        p.contentView = host
        reposition(p)
        p.orderFrontRegardless()
        self.panel = p
        self.hosting = host
        installScreenObserver()
    }

    public func hide() {
        close()
    }

    public func close() {
        if let obs = screenObserver {
            NotificationCenter.default.removeObserver(obs)
            screenObserver = nil
        }
        panel?.orderOut(nil)
        panel?.close()
        panel = nil
        hosting = nil
    }

    private func installScreenObserver() {
        guard screenObserver == nil else { return }
        screenObserver = NotificationCenter.default.addObserver(
            forName: NSApplication.didChangeScreenParametersNotification,
            object: nil,
            queue: .main
        ) { [weak self] _ in
            MainActor.assumeIsolated {
                guard let self, let panel = self.panel else { return }
                guard NSScreen.main ?? NSScreen.screens.first != nil else {
                    self.close()
                    return
                }
                self.reposition(panel)
            }
        }
    }

    private func reposition(_ panel: NSPanel) {
        guard let screen = NSScreen.main ?? NSScreen.screens.first else { return }
        let fit =
            panel.contentView?.fittingSize
            ?? NSSize(
                width: SparksMetrics.pillMinWidth, height: SparksMetrics.pillHeight)
        let width = min(max(fit.width, SparksMetrics.pillMinWidth), SparksMetrics.pillMaxWidth)
        let frame = screen.visibleFrame
        let x = frame.midX - width / 2
        let y = frame.maxY - SparksMetrics.pillHeight - SparksMetrics.hudTopMargin
        panel.setFrame(NSRect(x: x, y: y, width: width, height: SparksMetrics.pillHeight), display: true)
    }
}

struct SparksPresencePillView: View {
    let presence: SparksPresence
    let remoteMachineLabel: String?
    let onOpen: @MainActor () -> Void
    let onApprove: @MainActor (_ approvalId: String, _ decision: String) -> Void

    private var isDark: Bool { FlashThemeStore.shared.isDarkTheme }

    private var displayLabel: String {
        if let machine = remoteMachineLabel, !machine.isEmpty {
            return "\(machine) \u{00B7} \(presence.pillLabel)"
        }
        return presence.pillLabel
    }

    var body: some View {
        HStack(spacing: SparksMetrics.spaceS) {
            SparksEmblemView(size: SparksMetrics.emblemSize)
            Button(action: onOpen) {
                Text(displayLabel)
                    .font(SparksMetrics.captionFont)
                    .foregroundStyle(FlashStyle.textPrimary)
                    .lineLimit(SparksMetrics.singleLine)
            }
            .buttonStyle(StitchPlainButtonStyle())

            if let top = presence.topApproval {
                Button("Allow") { onApprove(top.approvalId, "allow_once") }
                    .font(SparksMetrics.microFont)
                    .foregroundStyle(FlashStyle.statusSuccess)
                    .buttonStyle(StitchPlainButtonStyle())
                Button("Deny") { onApprove(top.approvalId, "deny") }
                    .font(SparksMetrics.microFont)
                    .foregroundStyle(FlashStyle.statusDanger)
                    .buttonStyle(StitchPlainButtonStyle())
            }
        }
        .padding(.horizontal, SparksMetrics.spaceM)
        .frame(height: SparksMetrics.pillHeight)
        .background(
            Capsule(style: .continuous)
                .fill(FlashStyle.bgElevated)
        )
        .overlay(
            Capsule(style: .continuous)
                .strokeBorder(SparksMetrics.cardBorder(dark: isDark), lineWidth: SparksMetrics.dividerWidth)
        )
    }
}
