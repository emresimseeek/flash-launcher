import FlashCore
import SwiftUI

/// Sign-in band shown on Settings > Plugins for any plugin declaring an `oauth` block.
/// Uses a compact horizontal status + action layout instead of a heavy nested box.
struct PluginSignInPart: View {
    @Bindable var model: PluginSignInModel
    @FocusState private var signInFocused: Bool

    var body: some View {
        VStack(alignment: .leading, spacing: SettingsMetrics.rowSpacing) {
            HStack(alignment: .center, spacing: SettingsMetrics.rowSpacing) {
                HStack(spacing: SettingsMetrics.rowSpacing) {
                    Circle()
                        .fill(statusColor)
                        .frame(width: SettingsMetrics.welcomeStatusDot, height: SettingsMetrics.welcomeStatusDot)
                    Text(model.statusLine)
                        .font(FlashTextStyle.onboardingCaptionMedium)
                        .foregroundStyle(FlashStyle.textPrimary)
                        .accessibilityIdentifier("flash.plugins.oauth.status")
                }

                Spacer(minLength: 0)

                actionButtons
            }

            if model.record.state == .codeShown, !model.record.userCode.isEmpty {
                HStack(spacing: SettingsMetrics.rowSpacing) {
                    Text(model.record.userCode)
                        .font(FlashTextStyle.heading)
                        .foregroundStyle(FlashStyle.textPrimary)
                        .textSelection(.enabled)
                        .accessibilityIdentifier("flash.plugins.oauth.userCode")
                    if let expires = model.codeExpiresText {
                        Text(expires)
                            .font(FlashTextStyle.note)
                            .foregroundStyle(FlashStyle.textSecondary)
                    }
                }
            }

            if model.showsSetupRedirectURI {
                VStack(alignment: .leading, spacing: SettingsMetrics.notesBulletGap) {
                    Text("Redirect URI to add in your \(model.providerName) app:")
                        .font(FlashTextStyle.note)
                        .foregroundStyle(FlashStyle.textSecondary)
                    HStack(spacing: SettingsMetrics.rowSpacing) {
                        Text(model.record.setupRedirectURI)
                            .font(FlashTextStyle.keyword)
                            .foregroundStyle(FlashStyle.textPrimary)
                            .textSelection(.enabled)
                        Button("Copy") { model.copySetupRedirectURI() }
                            .accessibilityIdentifier("flash.plugins.oauth.copyRedirect")
                    }
                }
            }

            if let reason = model.reasonText {
                ControlNote(error: reason, warning: nil)
            }
            if let actionError = model.actionError {
                ControlNote(error: actionError, warning: nil)
            }

            ForEach(model.flagNotes, id: \.self) { note in
                Text(note)
                    .font(FlashTextStyle.note)
                    .foregroundStyle(FlashStyle.textSecondary)
            }

            if model.showsRevokeUnreachedLink {
                Button("Also remove Flash at \(model.providerName)") {
                    model.openManageURL()
                }
                .accessibilityIdentifier("flash.plugins.oauth.manageLink")
            }
        }
        .onChange(of: model.shouldFocusSignIn) { _, wantsFocus in
            if wantsFocus {
                signInFocused = true
                model.shouldFocusSignIn = false
            }
        }
        .onAppear {
            if model.shouldFocusSignIn {
                signInFocused = true
                model.shouldFocusSignIn = false
            }
        }
    }

    private var statusColor: Color {
        switch model.record.state {
        case .signedIn: FlashStyle.statusSuccess
        case .inBrowser, .codeShown, .starting, .finishing, .signingOut: FlashStyle.statusWarning
        case .signedOut: FlashStyle.textSecondary
        }
    }

    @ViewBuilder
    private var actionButtons: some View {
        HStack(spacing: SettingsMetrics.rowSpacing) {
            switch model.record.state {
            case .signedOut:
                StitchInvertedButton(
                    title: "Sign in with \(model.providerName)", keycap: nil, identifier: "flash.plugins.oauth.signIn"
                ) { model.signIn() }
                .focused($signInFocused)
            case .inBrowser:
                Button("Open Browser") { model.openBrowserAgain() }
                    .accessibilityIdentifier("flash.plugins.oauth.openAgain")
                Button("Cancel") { model.signOut() }
                    .accessibilityIdentifier("flash.plugins.oauth.cancel")
            case .codeShown:
                Button("Copy Code") { model.copyCode() }
                    .accessibilityIdentifier("flash.plugins.oauth.copyCode")
                Button("Open Browser") { model.openBrowserAgain() }
                    .accessibilityIdentifier("flash.plugins.oauth.openAgain")
                Button("Cancel") { model.signOut() }
                    .accessibilityIdentifier("flash.plugins.oauth.cancel")
            case .signedIn:
                Button("Sign Out") { model.signOut() }
                    .accessibilityIdentifier("flash.plugins.oauth.signOut")
            case .starting, .finishing, .signingOut:
                EmptyView()
            }
        }
    }
}
