import AppKit
import SwiftUI

/// Flash's public source repository, where the in-app "Star on GitHub" links lead.
public enum FlashProject {
    public static let repositoryURL = URL(string: "https://github.com/emresimseeek/flash-launcher")!

    /// Opens the repository in the default browser; injectable so tests never launch one.
    @MainActor public static var openRepository: @MainActor () -> Void = {
        NSWorkspace.shared.open(repositoryURL)
    }

    public static let documentationURL = URL(string: "https://developers.flashlauncher.app")!
    public static let issuesURL = URL(string: "https://github.com/emresimseeek/flash-launcher/issues")!

    @MainActor public static var openDocumentation: @MainActor () -> Void = {
        NSWorkspace.shared.open(documentationURL)
    }

    @MainActor public static var openIssues: @MainActor () -> Void = {
        NSWorkspace.shared.open(issuesURL)
    }
}

/// A quiet capsule with a gold star that opens the repository: secondary to whatever primary
/// button sits next to it.
struct GitHubStarButton: View {
    let isDark: Bool
    var title = "Star on GitHub"
    var identifier = "flash.github.star"
    @State private var isHovered = false

    var body: some View {
        Button {
            FlashProject.openRepository()
        } label: {
            HStack(spacing: OnboardingMetrics.capsuleButtonGap) {
                Image(systemName: "star.fill")
                    .font(FlashTextStyle.onboardingCaptionMedium)
                    .foregroundStyle(FlashStyle.statusWarning)
                Text(title)
                    .font(FlashTextStyle.onboardingCaptionMedium)
                    .foregroundStyle(FlashStyle.textPrimary)
            }
            .padding(.horizontal, SettingsMetrics.capsuleButtonPadH)
            .padding(.vertical, SettingsMetrics.capsuleButtonPadV)
            .background(
                Capsule()
                    .fill(FlashStyle.onboardingCardFill(dark: isDark, selected: isHovered))
                    .overlay(
                        Capsule().strokeBorder(
                            FlashStyle.onboardingCardBorder(dark: isDark, selected: false),
                            lineWidth: PageMetrics.dividerWidth))
            )
            .contentShape(Capsule())
        }
        .buttonStyle(StitchPlainButtonStyle())
        .onHover { isHovered = $0 }
        .accessibilityLabel(title)
        .accessibilityIdentifier(identifier)
    }
}
