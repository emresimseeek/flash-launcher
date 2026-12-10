import AppKit
import Observation
import SwiftUI

/// State for the small window shown when macOS refuses an Apple event command.
@MainActor
@Observable
public final class AutomationDeniedModel {
    public let title: String
    public let bodyText: String
    @ObservationIgnored public var onOpenSettings: (@MainActor () -> Void)?
    @ObservationIgnored public var onClose: (@MainActor () -> Void)?

    public init(target: AutomationTarget, commandTitle: String, panes: PaneNames = .current) {
        title = AutomationText.deniedSheetTitle(target: target)
        bodyText = AutomationText.deniedSheetBody(commandTitle: commandTitle, target: target, panes: panes)
    }

    public init(title: String, bodyText: String) {
        self.title = title
        self.bodyText = bodyText
    }

    public func openSystemSettings() {
        onOpenSettings?()
    }

    public func notNow() {
        onClose?()
    }
}

struct AutomationDeniedView: View {
    @Bindable var model: AutomationDeniedModel

    var body: some View {
        StitchWindowShell(
            width: SettingsMetrics.onboardingWidth, height: SettingsMetrics.onboardingHeight, showSheen: false
        ) { isDark in
            VStack(alignment: .leading, spacing: SettingsMetrics.sheetSpacing) {
                HStack(alignment: .top, spacing: SettingsMetrics.sheetSpacing) {
                    ZStack {
                        let iconBox = RoundedRectangle(
                            cornerRadius: OnboardingMetrics.permIconRadius, style: .continuous)
                        iconBox
                            .fill(FlashStyle.onboardingCardFill(dark: isDark, selected: true))
                            .overlay(
                                iconBox.strokeBorder(
                                    FlashStyle.onboardingCapsuleBorder(dark: isDark),
                                    lineWidth: PageMetrics.dividerWidth)
                            )
                        Image(systemName: "lock.fill")
                            .font(FlashTextStyle.onboardingPermGlyph)
                            .foregroundStyle(FlashStyle.textPrimary)
                    }
                    .frame(width: SettingsMetrics.sheetIconBox, height: SettingsMetrics.sheetIconBox)

                    VStack(alignment: .leading, spacing: OnboardingMetrics.smallGap) {
                        Text(model.title)
                            .font(FlashTextStyle.onboardingCardTitle)
                            .foregroundStyle(FlashStyle.textPrimary)
                            .accessibilityAddTraits(.isHeader)
                        Text(model.bodyText)
                            .font(FlashTextStyle.onboardingCaption)
                            .foregroundStyle(FlashStyle.textSecondary)
                    }
                }
                Spacer(minLength: 0)
                HStack(spacing: SettingsMetrics.sidebarRowPadH) {
                    Spacer(minLength: 0)
                    StitchPillButton(title: "Not Now", isDark: isDark, identifier: "flash.automation.denied.notnow") {
                        model.notNow()
                    }
                    .keyboardShortcut(.cancelAction)

                    StitchInvertedButton(
                        title: "Open System Settings", keycap: nil, identifier: "flash.automation.denied.open"
                    ) {
                        model.openSystemSettings()
                    }
                    .keyboardShortcut(.defaultAction)
                }
            }
            .padding(SettingsMetrics.sheetPaddingCompact)
        }
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("flash.automation.denied")
    }
}

/// Presents the Automation refused window through `HostedWindowController`.
@MainActor
public final class AutomationDeniedPresenter {
    private let panes: PaneNames
    private let openURL: @MainActor (URL) -> Void
    private let makeWindow: @MainActor () -> HostedWindowController
    private var host: HostedWindowController?
    public private(set) var model: AutomationDeniedModel?

    public init(
        panes: PaneNames = .current,
        openURL: @escaping @MainActor (URL) -> Void = { NSWorkspace.shared.open($0) },
        makeWindow: @escaping @MainActor () -> HostedWindowController
    ) {
        self.panes = panes
        self.openURL = openURL
        self.makeWindow = makeWindow
    }

    public var isVisible: Bool { model != nil }

    public func show(target: AutomationTarget, commandTitle: String) {
        showCustom(
            title: AutomationText.deniedSheetTitle(target: target),
            bodyText: AutomationText.deniedSheetBody(commandTitle: commandTitle, target: target, panes: panes),
            settingsURL: panes.automationURL)
    }

    public func showCustom(title: String, bodyText: String, settingsURL: URL) {
        let model = AutomationDeniedModel(title: title, bodyText: bodyText)
        model.onOpenSettings = { [weak self] in
            self?.openURL(settingsURL)
        }
        model.onClose = { [weak self] in self?.close() }
        self.model = model
        if host == nil {
            let window = makeWindow()
            window.onClose = { [weak self] in self?.model = nil }
            host = window
        }
        host?.show(AutomationDeniedView(model: model), model: model)
    }

    public func close() {
        host?.close()
        model = nil
    }
}
