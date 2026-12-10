import FlashCore
import Foundation
import Synchronization
import Testing

@testable import FlashKit

@MainActor
@Suite("Plugin OAuth Settings")
struct PluginOAuthTests {
    @Test func stateLinesAndFlagsMatchSpec() {
        let fake = FakeCore()
        var opened: [URL] = []
        var copied: [String] = []
        let model = PluginSignInModel(
            core: fake,
            openURL: { opened.append($0) },
            copyTransient: { copied.append($0) }
        )

        fake.state.withLock {
            $0.pluginOAuthRecord = OAuthGrantRecord(
                state: .signedOut,
                reason: .clientIdMissing,
                flags: [.userClientId, .throughFlashServer, .developmentRegistration, .scopesPartial],
                providerName: "Spotify",
                setupRedirectURI: "http://127.0.0.1/oauth/spotify",
                manageURL: "https://www.spotify.com/account/apps/"
            )
        }
        model.select(pluginId: "flash/spotify", hasSignIn: true)
        #expect(model.statusLine == "Not signed in to Spotify.")
        #expect(model.reasonText == "Enter your Client ID first.")
        #expect(model.showsSetupRedirectURI)
        #expect(model.flagNotes.count == 3)

        model.copySetupRedirectURI()
        #expect(copied == ["http://127.0.0.1/oauth/spotify"])

        fake.state.withLock {
            $0.pluginOAuthRecord = OAuthGrantRecord(
                state: .inBrowser,
                providerName: "Spotify",
                openURL: "https://accounts.spotify.com/authorize?state=abc"
            )
        }
        model.handleOAuthChanged(plugin: "flash/spotify")
        #expect(model.statusLine == "Finish signing in in your browser.")
        #expect(opened.count == 1)

        // Repeated reload with the same openURL does not reopen.
        model.reload()
        #expect(opened.count == 1)

        // Explicit Open Browser Again opens once more.
        model.openBrowserAgain()
        #expect(opened.count == 2)

        // Device flow code shown + Copy Code.
        fake.state.withLock {
            $0.pluginOAuthRecord = OAuthGrantRecord(
                state: .codeShown,
                flags: [.deviceFlow],
                codeExpiresAt: 1_764_374_400,
                providerName: "GitHub",
                openURL: "https://github.com/login/device",
                shownURI: "github.com/login/device",
                userCode: "WDJB-MJHT"
            )
        }
        model.handleOAuthChanged(plugin: "flash/spotify")
        #expect(model.statusLine == "Enter this code at github.com/login/device")
        #expect(model.codeExpiresText != nil)
        #expect(opened.count == 3)
        model.copyCode()
        #expect(copied.last == "WDJB-MJHT")

        // Signed in + Sign Out + revokeUnreached.
        fake.state.withLock {
            $0.pluginOAuthRecord = OAuthGrantRecord(
                state: .signedIn,
                signedInAt: 1_764_374_400,
                providerName: "GitHub"
            )
        }
        model.handleOAuthChanged(plugin: "flash/spotify")
        #expect(model.statusLine.hasPrefix("Signed in to GitHub on "))
        model.signOut()
        #expect(fake.state.withLock { $0.pluginSignOutCalls } == ["flash/spotify"])

        fake.state.withLock {
            $0.pluginOAuthRecord = OAuthGrantRecord(
                state: .signedOut,
                flags: [.revokeUnreached],
                providerName: "Spotify",
                manageURL: "https://www.spotify.com/account/apps/"
            )
        }
        model.handleOAuthChanged(plugin: "flash/spotify")
        #expect(model.showsRevokeUnreachedLink)
        model.openManageURL()
        #expect(opened.count == 4)
    }

    @Test func allReasonTextsAreNonEmpty() {
        let reasons: [OAuthReason] = [
            .offline, .proxy, .proxyAutoUnsupported, .tls, .declined, .timedOut,
            .codeExpired, .expired, .scopesChanged, .clientIdChanged, .clientIdMissing,
            .portInUse, .provider, .server, .rateLimited, .secretStore, .unavailable,
            .adminConsent,
        ]
        #expect(PluginSignInModel.text(for: .none, provider: "Spotify", hostStatus: 0) == nil)
        for reason in reasons {
            let line = PluginSignInModel.text(for: reason, provider: "Spotify", hostStatus: -25293)
            #expect(line != nil && !(line?.isEmpty ?? true))
        }
    }

    @Test func focusRuleFocusesSignInWhenNoMissingSetting() {
        let fake = FakeCore()
        fake.pluginCalls.withLock {
            $0.installed = [
                InstalledPlugin(
                    state: .needsSetup,
                    hasSignIn: true,
                    id: "flash/spotify",
                    name: "Spotify"
                )
            ]
        }
        let pluginsModel = PluginsSettingsModel(core: fake)
        pluginsModel.reload()
        pluginsModel.select("flash/spotify")
        #expect(pluginsModel.focusedFieldKey == nil)
        #expect(pluginsModel.signIn.shouldFocusSignIn)
    }

    @Test func loopbackFollowOpenerRefusesNonLoopbackAndSecondRedirect() {
        #expect(LoopbackFollowOpener.isAllowedLoopbackURL(URL(string: "http://127.0.0.1:5000/a")!))
        #expect(!LoopbackFollowOpener.isAllowedLoopbackURL(URL(string: "https://example.com/a")!))
        #expect(!LoopbackFollowOpener.isAllowedLoopbackURL(URL(string: "http://localhost:5000/a")!))

        let opener = LoopbackFollowOpener()
        let first = URLRequest(url: URL(string: "http://127.0.0.1:5001/oauth/spotify?code=1")!)
        let second = URLRequest(url: URL(string: "http://127.0.0.1:5001/oauth/spotify?code=2")!)
        let remote = URLRequest(url: URL(string: "https://evil.example/redirect")!)

        #expect(opener.decideRedirect(to: remote) == nil)
        #expect(opener.decideRedirect(to: first) != nil)
        #expect(opener.decideRedirect(to: second) == nil)

        // Independent tasks each get their own redirect budget.
        let taskA = NSObject()
        let taskB = NSObject()
        let keyA = ObjectIdentifier(taskA)
        let keyB = ObjectIdentifier(taskB)
        #expect(opener.decideRedirect(to: first, taskKey: keyA) != nil)
        #expect(opener.decideRedirect(to: second, taskKey: keyA) == nil)
        #expect(opener.decideRedirect(to: first, taskKey: keyB) != nil)
        #expect(opener.decideRedirect(to: second, taskKey: keyB) == nil)
    }
}
