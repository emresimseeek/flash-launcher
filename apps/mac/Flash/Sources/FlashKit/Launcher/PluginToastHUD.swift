import AppKit
import FlashCore

/// Non-blocking in-launcher toast banner for plugin `ctx.toast(...)` notifications.
/// Keyed by `toast.id` so a newer event updates an `.animated` toast in place.
@MainActor
public final class PluginToastBannerView: NSView {
    private let iconView = NSImageView()
    private let spinner = NSProgressIndicator()
    private let titleLabel = NSTextField(labelWithString: "")
    private let messageLabel = NSTextField(labelWithString: "")
    private let stack = NSStackView()
    public private(set) var currentToast: PluginToastEvent?

    public override init(frame frameRect: NSRect) {
        super.init(frame: frameRect)
        wantsLayer = true
        layer?.cornerRadius = RichUIMetrics.toastRadius
        layer?.borderWidth = RichUIMetrics.dividerWidth
        setAccessibilityIdentifier("flash.plugin.toast")

        iconView.imageScaling = .scaleProportionallyDown
        iconView.translatesAutoresizingMaskIntoConstraints = false
        NSLayoutConstraint.activate([
            iconView.widthAnchor.constraint(equalToConstant: RichUIMetrics.hudIconSize),
            iconView.heightAnchor.constraint(equalToConstant: RichUIMetrics.hudIconSize),
        ])

        spinner.style = .spinning
        spinner.isDisplayedWhenStopped = false
        spinner.translatesAutoresizingMaskIntoConstraints = false
        NSLayoutConstraint.activate([
            spinner.widthAnchor.constraint(equalToConstant: RichUIMetrics.hudIconSize),
            spinner.heightAnchor.constraint(equalToConstant: RichUIMetrics.hudIconSize),
        ])

        titleLabel.font = RichUIMetrics.toastTitleFont
        titleLabel.lineBreakMode = .byTruncatingTail
        messageLabel.font = RichUIMetrics.toastMessageFont
        messageLabel.lineBreakMode = .byTruncatingTail

        stack.orientation = .horizontal
        stack.alignment = .centerY
        stack.spacing = RichUIMetrics.hudGap
        stack.translatesAutoresizingMaskIntoConstraints = false
        stack.addArrangedSubview(spinner)
        stack.addArrangedSubview(iconView)
        stack.addArrangedSubview(titleLabel)
        stack.addArrangedSubview(messageLabel)
        addSubview(stack)
        NSLayoutConstraint.activate([
            stack.leadingAnchor.constraint(equalTo: leadingAnchor, constant: RichUIMetrics.toastPaddingH),
            stack.trailingAnchor.constraint(equalTo: trailingAnchor, constant: -RichUIMetrics.toastPaddingH),
            stack.centerYAnchor.constraint(equalTo: centerYAnchor),
            heightAnchor.constraint(equalToConstant: RichUIMetrics.toastHeight),
        ])
        isHidden = true
        resolveColors()
    }

    @available(*, unavailable)
    public required init?(coder: NSCoder) {
        nil
    }

    public func show(_ toast: PluginToastEvent) {
        currentToast = toast
        titleLabel.stringValue = toast.title
        messageLabel.stringValue = toast.message
        messageLabel.isHidden = toast.message.isEmpty
        if toast.style == .animated {
            iconView.isHidden = true
            spinner.isHidden = false
            spinner.startAnimation(nil)
        } else {
            spinner.stopAnimation(nil)
            spinner.isHidden = true
            let symbol =
                RichUISymbols.symbolName(for: toast.icon)
                ?? (toast.style == .failure ? "xmark.circle.fill" : "checkmark.circle.fill")
            iconView.image = NSImage(systemSymbolName: symbol, accessibilityDescription: nil)
            iconView.isHidden = false
        }
        isHidden = false
        resolveColors()
    }

    public func dismiss() {
        spinner.stopAnimation(nil)
        currentToast = nil
        isHidden = true
    }

    public override func viewDidChangeEffectiveAppearance() {
        super.viewDidChangeEffectiveAppearance()
        resolveColors()
    }

    public func resolveColors() {
        let dark = effectiveAppearance.isDark
        layer?.backgroundColor = RichUIColors.toastBackground(dark: dark).cgColor
        layer?.borderColor = RichUIColors.toastBorder(dark: dark).cgColor
        titleLabel.textColor = RichUIColors.toastTitle(dark: dark)
        messageLabel.textColor = RichUIColors.toastMessage(dark: dark)
        if let style = currentToast?.style {
            iconView.contentTintColor = RichUIColors.toastAccent(style: style, dark: dark)
        }
    }
}

/// Floating Space Black Matte HUD pill for `ctx.hud(...)` notifications.
/// Works even when the launcher panel is hidden and never steals keyboard focus.
@MainActor
public final class PluginHUDPresenter {
    private var panel: NSPanel?
    private let iconView = NSImageView()
    private let label = NSTextField(labelWithString: "")
    private var dismissWork: (any ScheduledWork)?
    private let scheduler: Scheduler
    private let headless: Bool
    public private(set) var activeHUD: PluginToastEvent?

    public init(scheduler: Scheduler, headless: Bool = false) {
        self.scheduler = scheduler
        self.headless = headless
    }

    public func show(_ event: PluginToastEvent) {
        dismissWork?.cancel()
        activeHUD = event
        if !headless {
            presentWindow(for: event)
        }
        dismissWork = scheduler.schedule(after: RichUIMetrics.hudDismissDelay) { [weak self] in
            self?.dismiss()
        }
    }

    public func dismiss() {
        dismissWork?.cancel()
        dismissWork = nil
        activeHUD = nil
        panel?.orderOut(nil)
    }

    private func presentWindow(for event: PluginToastEvent) {
        let hud = panel ?? makePanel()
        panel = hud
        let dark = hud.effectiveAppearance.isDark
        hud.contentView?.layer?.backgroundColor = RichUIColors.hudBackground(dark: dark).cgColor
        hud.contentView?.layer?.borderColor = RichUIColors.hudBorder(dark: dark).cgColor
        label.textColor = RichUIColors.hudText(dark: dark)
        label.stringValue = event.title
        if let symbol = RichUISymbols.symbolName(for: event.icon) {
            iconView.image = NSImage(systemSymbolName: symbol, accessibilityDescription: nil)
            iconView.contentTintColor = RichUIColors.hudText(dark: dark)
            iconView.isHidden = false
        } else {
            iconView.isHidden = true
        }
        let textSize = label.intrinsicContentSize
        let iconWidth: CGFloat = iconView.isHidden ? .zero : (RichUIMetrics.hudIconSize + RichUIMetrics.hudGap)
        let width = min(
            RichUIMetrics.hudMaxWidth,
            textSize.width + iconWidth + RichUIMetrics.hudPaddingH + RichUIMetrics.hudPaddingH
        )
        let screen = NSScreen.main ?? NSScreen.screens.first
        let visible =
            screen?.visibleFrame
            ?? NSRect(x: .zero, y: .zero, width: RichUIMetrics.hudMaxWidth, height: RichUIMetrics.hudHeight)
        let originX = visible.midX - (width / 2)
        let originY = visible.minY + RichUIMetrics.hudBottomMargin
        hud.setFrame(NSRect(x: originX, y: originY, width: width, height: RichUIMetrics.hudHeight), display: true)
        hud.orderFrontRegardless()
    }

    private func makePanel() -> NSPanel {
        let hud = NSPanel(
            contentRect: NSRect(x: .zero, y: .zero, width: RichUIMetrics.hudMaxWidth, height: RichUIMetrics.hudHeight),
            styleMask: [.borderless, .nonactivatingPanel],
            backing: .buffered,
            defer: true
        )
        hud.isOpaque = false
        hud.backgroundColor = .clear
        hud.hasShadow = true
        hud.level = .statusBar
        hud.ignoresMouseEvents = true
        hud.collectionBehavior = [.canJoinAllSpaces, .transient, .ignoresCycle]
        let container = NSView()
        container.wantsLayer = true
        container.layer?.cornerRadius = RichUIMetrics.hudRadius
        container.layer?.borderWidth = RichUIMetrics.dividerWidth
        container.setAccessibilityIdentifier("flash.plugin.hud")

        iconView.imageScaling = .scaleProportionallyDown
        iconView.translatesAutoresizingMaskIntoConstraints = false
        NSLayoutConstraint.activate([
            iconView.widthAnchor.constraint(equalToConstant: RichUIMetrics.hudIconSize),
            iconView.heightAnchor.constraint(equalToConstant: RichUIMetrics.hudIconSize),
        ])
        label.font = RichUIMetrics.hudFont
        label.lineBreakMode = .byTruncatingTail

        let stack = NSStackView(views: [iconView, label])
        stack.orientation = .horizontal
        stack.alignment = .centerY
        stack.spacing = RichUIMetrics.hudGap
        stack.translatesAutoresizingMaskIntoConstraints = false
        container.addSubview(stack)
        NSLayoutConstraint.activate([
            stack.centerXAnchor.constraint(equalTo: container.centerXAnchor),
            stack.centerYAnchor.constraint(equalTo: container.centerYAnchor),
            stack.leadingAnchor.constraint(
                greaterThanOrEqualTo: container.leadingAnchor, constant: RichUIMetrics.hudPaddingH),
            stack.trailingAnchor.constraint(
                lessThanOrEqualTo: container.trailingAnchor, constant: -RichUIMetrics.hudPaddingH),
        ])
        hud.contentView = container
        return hud
    }
}
