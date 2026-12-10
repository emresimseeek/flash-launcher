import FlashCore
import SwiftUI

struct AccountPage: View {
    @Bindable var model: AccountModel

    var body: some View {
        SettingsPageLayout(title: "Account") {
            if model.record.flags.contains(.developmentServer), !model.record.serverOrigin.isEmpty {
                Section {
                    Text("Development server: \(model.record.serverOrigin)")
                        .font(FlashTextStyle.note)
                        .foregroundStyle(FlashStyle.textSecondary)
                        .accessibilityIdentifier("flash.account.devServer")
                }
            }

            switch model.record.state {
            case .signedOut:
                signedOutSection
            case .starting:
                startingSection
            case .awaitingApproval:
                awaitingApprovalSection
            case .signedIn:
                signedInSection
            case .signingOut:
                signingOutSection
            }
        }
        .onAppear { model.onAppear() }
    }

    private var signedOutSection: some View {
        Section {
            Text("Sign in to your Flash account. Flash works without one.")
                .font(FlashTextStyle.body)
            HStack {
                Button("Sign In…") { model.signIn() }
                    .accessibilityIdentifier("flash.account.signIn")
                Spacer()
            }
            Text("Sign-in happens in your browser. No account yet? You can create one there.")
                .font(FlashTextStyle.note)
                .foregroundStyle(FlashStyle.textSecondary)
            reasonNote
        }
    }

    private var startingSection: some View {
        Section {
            HStack {
                ProgressView()
                Text("Getting a sign-in code…")
                    .font(FlashTextStyle.body)
            }
            Button("Cancel") { model.signOut() }
                .accessibilityIdentifier("flash.account.cancel")
        }
    }

    private var awaitingApprovalSection: some View {
        Section {
            Text(model.record.userCode)
                .font(FlashTextStyle.pageTitle)
                .textSelection(.enabled)
                .accessibilityIdentifier("flash.account.userCode")
            Text(
                "Your browser opened \(model.displayVerificationHost). Check that it shows this code, then approve."
            )
            .font(FlashTextStyle.body)
            if let expires = model.codeExpiresText {
                Text(expires)
                    .font(FlashTextStyle.note)
                    .foregroundStyle(FlashStyle.textSecondary)
            }
            HStack {
                Button("Open Browser Again") { model.openBrowserAgain() }
                    .accessibilityIdentifier("flash.account.openBrowser")
                Button("Copy Code") { model.copyCode() }
                    .accessibilityIdentifier("flash.account.copyCode")
                Button("Cancel") { model.signOut() }
                    .accessibilityIdentifier("flash.account.cancel")
            }
            reasonNote
        }
    }

    private var signedInSection: some View {
        Group {
            Section {
                Text(
                    model.record.email.isEmpty
                        ? "Signed in"
                        : "Signed in as \(model.record.email)"
                )
                .font(FlashTextStyle.heading)
                .accessibilityIdentifier("flash.account.email")
                Text(model.twoFactorText)
                    .font(FlashTextStyle.body)
                reasonNote
            }

            if let banner = model.recoveryBannerText {
                Section {
                    Text(banner)
                        .font(FlashTextStyle.body)
                        .foregroundStyle(FlashStyle.statusDanger)
                    Button("Not you?") { model.openManageAccount() }
                        .accessibilityIdentifier("flash.account.notYou")
                }
            }

            if let banner = model.deletionBannerText {
                Section {
                    Text(banner)
                        .font(FlashTextStyle.body)
                        .foregroundStyle(FlashStyle.statusDanger)
                }
            }

            if let banner = model.emailChangeBannerText {
                Section {
                    Text(banner)
                        .font(FlashTextStyle.note)
                        .foregroundStyle(FlashStyle.textSecondary)
                }
            }

            SyncSectionView(model: model)

            Section {
                HStack {
                    Button("Manage Account…") { model.openManageAccount() }
                        .accessibilityIdentifier("flash.account.manage")
                    Spacer()
                    Button("Sign Out") { model.signOut() }
                        .accessibilityIdentifier("flash.account.signOut")
                }
            }
        }
    }

    private var signingOutSection: some View {
        Section {
            HStack {
                ProgressView()
                Text("Signing out…")
                    .font(FlashTextStyle.body)
            }
        }
    }

    @ViewBuilder
    private var reasonNote: some View {
        if let message = model.actionError ?? model.reasonText {
            Text(message)
                .font(FlashTextStyle.note)
                .foregroundStyle(FlashStyle.statusDanger)
                .accessibilityIdentifier("flash.account.reason")
        }
    }
}
