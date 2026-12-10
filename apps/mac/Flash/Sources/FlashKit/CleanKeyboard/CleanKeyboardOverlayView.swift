import AppKit
import Observation
import SwiftUI

/// Observable state bound to the floating Clean Keyboard HUD.
@MainActor
@Observable
public final class CleanKeyboardOverlayModel {
    public var remainingSeconds: Int

    public init(remainingSeconds: Int = CleanKeyboardController.autoUnlockSeconds) {
        self.remainingSeconds = max(0, remainingSeconds)
    }

    public var timerText: String {
        let clamped = max(0, remainingSeconds)
        let mins = clamped / 60
        let secs = clamped % 60
        return secs < 10 ? "\(mins):0\(secs)" : "\(mins):\(secs)"
    }
}

/// Hosts the floating Clean Keyboard overlay panel; swapped out in unit tests.
@MainActor
public protocol CleanKeyboardOverlayHost: AnyObject {
    func show(model: CleanKeyboardOverlayModel, onUnlock: @escaping @MainActor () -> Void)
    func hide()
}

/// Live AppKit floating panel displaying `CleanKeyboardOverlayView`.
@MainActor
public final class LiveCleanKeyboardOverlayHost: CleanKeyboardOverlayHost {
    private var panel: FloatingPanel?
    private let orderWindow: @MainActor (NSWindow) -> Void

    public init(orderWindow: @escaping @MainActor (NSWindow) -> Void = { $0.orderFrontRegardless() }) {
        self.orderWindow = orderWindow
    }

    public func show(model: CleanKeyboardOverlayModel, onUnlock: @escaping @MainActor () -> Void) {
        hide()
        let overlay = FloatingPanel(
            contentRect: .zero, defer: false, accessibilityIdentifier: "flash.cleanKeyboard.overlay")
        overlay.becomesKeyOnlyIfNeeded = true
        let rootView = CleanKeyboardOverlayView(model: model, onUnlock: onUnlock)
        let hosting = NSHostingView(rootView: rootView)
        let fitting = hosting.fittingSize
        overlay.contentView = hosting
        overlay.setContentSize(fitting)
        let visibleFrame = (NSScreen.main ?? NSScreen.screens.first)?.visibleFrame ?? .zero
        let origin = NSPoint(
            x: visibleFrame.midX - fitting.width / 2,
            y: visibleFrame.midY - fitting.height / 2)
        overlay.setFrameOrigin(origin)
        orderWindow(overlay)
        self.panel = overlay
    }

    public func hide() {
        panel?.orderOut(nil)
        panel?.close()
        panel = nil
    }
}

/// Token-driven SwiftUI HUD shown while keyboard input is blocked for cleaning.
public struct CleanKeyboardOverlayView: View {
    @Bindable var model: CleanKeyboardOverlayModel
    let onUnlock: @MainActor () -> Void

    public init(model: CleanKeyboardOverlayModel, onUnlock: @escaping @MainActor () -> Void) {
        self.model = model
        self.onUnlock = onUnlock
    }

    public var body: some View {
        VStack(spacing: CleanKeyboardMetrics.gap) {
            Image(systemName: "keyboard.badge.ellipsis")
                .font(FlashTextStyle.cleanKeyboardIcon)
                .foregroundStyle(FlashStyle.accentFill)
            Text("Keyboard Locked for Cleaning")
                .font(FlashTextStyle.cleanKeyboardTitle)
                .foregroundStyle(FlashStyle.textPrimary)
                .multilineTextAlignment(.center)
            Text("Keys are blocked; trackpad remains active.")
                .font(FlashTextStyle.note)
                .foregroundStyle(FlashStyle.textSecondary)
                .multilineTextAlignment(.center)
            Text("Auto-unlocks in \(model.timerText)")
                .font(FlashTextStyle.cleanKeyboardTimer)
                .foregroundStyle(FlashStyle.textSecondary)
            Button(action: onUnlock) {
                Text("Unlock (\u{2318}\u{2303}U)")
                    .font(FlashTextStyle.subheading)
                    .foregroundStyle(FlashStyle.accentOnFill)
                    .padding(.horizontal, CleanKeyboardMetrics.padding)
                    .padding(.vertical, CleanKeyboardMetrics.gap)
                    .background(FlashStyle.accentFill)
                    .clipShape(RoundedRectangle(cornerRadius: CleanKeyboardMetrics.controlRadius))
            }
            .buttonStyle(StitchPlainButtonStyle())
            .accessibilityIdentifier("flash.cleanKeyboard.unlock")
        }
        .padding(CleanKeyboardMetrics.padding)
        .frame(width: CleanKeyboardMetrics.width)
        .background(FlashStyle.bgElevated)
        .clipShape(RoundedRectangle(cornerRadius: CleanKeyboardMetrics.radius))
        .overlay(
            RoundedRectangle(cornerRadius: CleanKeyboardMetrics.radius)
                .stroke(FlashStyle.strokeControl, lineWidth: CleanKeyboardMetrics.dividerWidth)
        )
    }
}
