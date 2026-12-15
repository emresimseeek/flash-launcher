import AppKit
import Carbon.HIToolbox
import Foundation
import QuartzCore

/// Borderless, non-activating floating panel anchored beneath the Now Playing menu bar pill.
/// Animates in and out with a spring scale + slide + fade (respecting Reduce Motion) and
/// dismisses cleanly on outside clicks, Escape, or app switch without stealing focus.
@MainActor
public final class NowPlayingMenuPanel: NSPanel {
    private final class BorderedEffectView: NSVisualEffectView {
        var onAppearanceChanged: (() -> Void)?

        override func viewDidChangeEffectiveAppearance() {
            super.viewDidChangeEffectiveAppearance()
            onAppearanceChanged?()
        }
    }

    public private(set) var isPresented = false
    public var onDidClose: (@MainActor () -> Void)?

    private let widget: NowPlayingMenuWidgetView
    private let containerView: BorderedEffectView
    private weak var anchorWindow: NSWindow?
    private var globalMouseMonitor: Any?
    private var localEventMonitor: Any?
    private var workspaceObserver: NSObjectProtocol?
    private var animationToken: UInt64 = 0

    public init(widget: NowPlayingMenuWidgetView) {
        self.widget = widget
        let size = NSSize(width: SurfaceCraftMetrics.mediaMenuWidth, height: SurfaceCraftMetrics.mediaMenuHeight)
        let container = BorderedEffectView(frame: NSRect(origin: .zero, size: size))
        container.material = .popover
        container.blendingMode = .behindWindow
        container.state = .active
        container.wantsLayer = true
        container.layer?.cornerRadius = SurfaceCraftMetrics.mediaMenuPanelRadius
        container.layer?.masksToBounds = true
        container.layer?.borderWidth = PanelMetrics.dividerWidth
        self.containerView = container

        super.init(
            contentRect: NSRect(origin: .zero, size: size),
            styleMask: [.nonactivatingPanel, .borderless],
            backing: .buffered,
            defer: false
        )

        isFloatingPanel = true
        level = .popUpMenu
        hidesOnDeactivate = false
        becomesKeyOnlyIfNeeded = true
        collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary, .ignoresCycle]
        isOpaque = false
        backgroundColor = .clear
        hasShadow = true
        isReleasedWhenClosed = false
        animationBehavior = .none
        appearance = FlashThemeStore.shared.preferredNSAppearance
        setAccessibilityIdentifier("flash.media.menuPanel")

        widget.translatesAutoresizingMaskIntoConstraints = false
        container.addSubview(widget)
        NSLayoutConstraint.activate([
            widget.leadingAnchor.constraint(equalTo: container.leadingAnchor),
            widget.trailingAnchor.constraint(equalTo: container.trailingAnchor),
            widget.topAnchor.constraint(equalTo: container.topAnchor),
            widget.bottomAnchor.constraint(equalTo: container.bottomAnchor),
        ])
        contentView = container
        container.onAppearanceChanged = { [weak self] in
            self?.applyChromePalette()
        }
        applyChromePalette()
    }

    public override var canBecomeKey: Bool { false }
    public override var canBecomeMain: Bool { false }

    public override func cancelOperation(_ sender: Any?) {
        dismiss(animated: true)
    }

    /// Computes the panel screen frame anchored below `anchorRect` and clamped to `visibleFrame`.
    public static func anchoredFrame(
        panelSize: NSSize,
        anchorRect: NSRect,
        visibleFrame: NSRect
    ) -> NSRect {
        let gap = SurfaceCraftMetrics.mediaMenuPanelAnchorGap
        let inset = SurfaceCraftMetrics.mediaMenuPanelScreenInset
        let idealX = anchorRect.midX - panelSize.width / SurfaceCraftMetrics.mediaHalfRadiusDivisor
        let minX = visibleFrame.minX + inset
        let maxX = max(minX, visibleFrame.maxX - panelSize.width - inset)
        let clampedX = min(max(idealX, minX), maxX)

        let idealY = anchorRect.minY - gap - panelSize.height
        let minY = visibleFrame.minY + inset
        let maxY = max(minY, visibleFrame.maxY - panelSize.height - inset)
        let clampedY = min(max(idealY, minY), maxY)
        return NSRect(x: clampedX.rounded(), y: clampedY.rounded(), width: panelSize.width, height: panelSize.height)
    }

    /// Presents the panel anchored below `button` with a smooth spring entrance animation.
    public func present(anchoredTo button: NSStatusBarButton) {
        animationToken &+= 1
        anchorWindow = button.window
        appearance = FlashThemeStore.shared.preferredNSAppearance
        applyChromePalette()

        let panelSize = NSSize(width: SurfaceCraftMetrics.mediaMenuWidth, height: SurfaceCraftMetrics.mediaMenuHeight)
        let anchorScreenRect: NSRect
        let visibleFrame: NSRect
        if let btnWindow = button.window {
            let inWindow = button.convert(button.bounds, to: nil)
            anchorScreenRect = btnWindow.convertToScreen(inWindow)
            visibleFrame =
                btnWindow.screen?.visibleFrame
                ?? NSScreen.main?.visibleFrame
                ?? NSRect(origin: .zero, size: panelSize)
        } else {
            visibleFrame = NSScreen.main?.visibleFrame ?? NSRect(origin: .zero, size: panelSize)
            anchorScreenRect = NSRect(x: visibleFrame.maxX, y: visibleFrame.maxY, width: 0, height: 0)
        }

        let targetFrame = Self.anchoredFrame(
            panelSize: panelSize,
            anchorRect: anchorScreenRect,
            visibleFrame: visibleFrame
        )
        setFrame(targetFrame, display: false)
        isPresented = true
        widget.setPanelVisible(true)
        installMonitors()

        if NSWorkspace.shared.accessibilityDisplayShouldReduceMotion {
            containerView.layer?.removeAllAnimations()
            containerView.layer?.transform = CATransform3DIdentity
            alphaValue = SurfaceCraftMetrics.mediaMenuPanelVisibleAlpha
            orderFrontRegardless()
            return
        }

        containerView.layoutSubtreeIfNeeded()
        let startTransform = Self.entranceTransform(bounds: containerView.bounds)
        containerView.layer?.removeAllAnimations()
        containerView.layer?.transform = startTransform
        alphaValue = SurfaceCraftMetrics.mediaMenuPanelHiddenAlpha
        orderFrontRegardless()

        let spring = CASpringAnimation(keyPath: "transform")
        spring.fromValue = NSValue(caTransform3D: startTransform)
        spring.toValue = NSValue(caTransform3D: CATransform3DIdentity)
        spring.mass = SurfaceCraftMetrics.mediaMenuPanelSpringMass
        spring.stiffness = SurfaceCraftMetrics.mediaMenuPanelSpringStiffness
        spring.damping = SurfaceCraftMetrics.mediaMenuPanelSpringDamping
        spring.duration = spring.settlingDuration
        containerView.layer?.transform = CATransform3DIdentity
        containerView.layer?.add(spring, forKey: "flash.media.panel.open")

        NSAnimationContext.runAnimationGroup { context in
            context.duration = SurfaceCraftMetrics.mediaMenuPanelOpenDuration
            context.timingFunction = CAMediaTimingFunction(name: .easeOut)
            self.animator().alphaValue = SurfaceCraftMetrics.mediaMenuPanelVisibleAlpha
        }
    }

    /// Dismisses the panel cleanly, cancelling monitors and stopping widget animations.
    public func dismiss(animated: Bool = true) {
        let wasActive = isPresented || isVisible
        isPresented = false
        removeMonitors()
        widget.setPanelVisible(false)
        guard wasActive else { return }

        animationToken &+= 1
        let token = animationToken

        if !animated || NSWorkspace.shared.accessibilityDisplayShouldReduceMotion {
            containerView.layer?.removeAllAnimations()
            containerView.layer?.transform = CATransform3DIdentity
            orderOut(nil)
            alphaValue = SurfaceCraftMetrics.mediaMenuPanelVisibleAlpha
            onDidClose?()
            return
        }

        let exitTransform = Self.entranceTransform(bounds: containerView.bounds)
        let slide = CABasicAnimation(keyPath: "transform")
        slide.fromValue = NSValue(caTransform3D: CATransform3DIdentity)
        slide.toValue = NSValue(caTransform3D: exitTransform)
        slide.duration = SurfaceCraftMetrics.mediaMenuPanelCloseDuration
        slide.timingFunction = CAMediaTimingFunction(name: .easeIn)
        containerView.layer?.transform = exitTransform
        containerView.layer?.add(slide, forKey: "flash.media.panel.close")

        NSAnimationContext.runAnimationGroup(
            { context in
                context.duration = SurfaceCraftMetrics.mediaMenuPanelCloseDuration
                context.timingFunction = CAMediaTimingFunction(name: .easeIn)
                self.animator().alphaValue = SurfaceCraftMetrics.mediaMenuPanelHiddenAlpha
            },
            completionHandler: { [weak self] in
                Task { @MainActor [weak self] in
                    guard let self, self.animationToken == token else { return }
                    self.containerView.layer?.removeAllAnimations()
                    self.containerView.layer?.transform = CATransform3DIdentity
                    self.orderOut(nil)
                    self.alphaValue = SurfaceCraftMetrics.mediaMenuPanelVisibleAlpha
                    self.onDidClose?()
                }
            }
        )
    }

    private func applyChromePalette() {
        let dark = containerView.effectiveAppearance.bestMatch(from: [.darkAqua, .aqua]) == .darkAqua
        containerView.layer?.borderColor = SurfaceCraftMetrics.mediaMenuPanelBorder(dark: dark).cgColor
    }

    private static func entranceTransform(bounds: CGRect) -> CATransform3D {
        let scale = SurfaceCraftMetrics.mediaMenuPanelInitialScale
        let slideY = SurfaceCraftMetrics.mediaMenuPanelSlideOffset
        let cx = bounds.midX
        let topY = bounds.maxY
        var transform = CATransform3DIdentity
        transform = CATransform3DTranslate(transform, cx, topY + slideY, 0)
        transform = CATransform3DScale(transform, scale, scale, 1)
        transform = CATransform3DTranslate(transform, -cx, -topY, 0)
        return transform
    }

    private func installMonitors() {
        removeMonitors()
        globalMouseMonitor = NSEvent.addGlobalMonitorForEvents(
            matching: [.leftMouseDown, .rightMouseDown, .otherMouseDown]
        ) { [weak self] _ in
            Task { @MainActor [weak self] in
                self?.dismiss(animated: true)
            }
        }
        localEventMonitor = NSEvent.addLocalMonitorForEvents(
            matching: [.leftMouseDown, .rightMouseDown, .otherMouseDown, .keyDown]
        ) { [weak self] event in
            guard let self, self.isPresented else { return event }
            if event.type == .keyDown {
                if event.keyCode == UInt16(kVK_Escape) {
                    self.dismiss(animated: true)
                    return nil
                }
                return event
            }
            if event.window === self {
                return event
            }
            if let anchorWindow = self.anchorWindow, event.window === anchorWindow {
                return event
            }
            self.dismiss(animated: true)
            return event
        }
        workspaceObserver = NSWorkspace.shared.notificationCenter.addObserver(
            forName: NSWorkspace.didActivateApplicationNotification,
            object: nil,
            queue: .main
        ) { [weak self] _ in
            Task { @MainActor [weak self] in
                self?.dismiss(animated: true)
            }
        }
    }

    private func removeMonitors() {
        if let globalMouseMonitor {
            NSEvent.removeMonitor(globalMouseMonitor)
            self.globalMouseMonitor = nil
        }
        if let localEventMonitor {
            NSEvent.removeMonitor(localEventMonitor)
            self.localEventMonitor = nil
        }
        if let workspaceObserver {
            NSWorkspace.shared.notificationCenter.removeObserver(workspaceObserver)
            self.workspaceObserver = nil
        }
    }
}
