import FlashCore
import Foundation
import Synchronization
import Testing

@testable import FlashKit

@Suite struct PluginSettingsAndTrustTests {
    @Test func secretsResponderMakesZeroStoreCallsAtLaunchAndSweepsOrphansAfterShrink() async {
        let store = PluginMemorySecretStore([
            "demo/a": ["tok": "secret-a"],
            "demo/orphan": ["tok": "secret-orphan"],
        ])
        let responder = SecretsResponder(store: store)

        // While loading, never touch store.
        await withCheckedContinuation { done in
            responder.observePlugins([InstalledPlugin(state: .loading, id: "", folder: "/tmp/a")]) {
                done.resume()
            }
        }
        #expect(store.readCount == 0)
        #expect(store.allPluginIdsCount == 0)

        // Initial settled list at launch: records baseline, still zero store calls.
        await withCheckedContinuation { done in
            responder.observePlugins([
                InstalledPlugin(state: .ready, id: "demo/a"),
                InstalledPlugin(state: .ready, id: "demo/b"),
            ]) { done.resume() }
        }
        #expect(store.readCount == 0)
        #expect(store.allPluginIdsCount == 0)

        // When installed set changes (demo/b removed), sweep runs and deletes demo/orphan.
        await withCheckedContinuation { done in
            responder.observePlugins([InstalledPlugin(state: .ready, id: "demo/a")]) {
                done.resume()
            }
        }
        #expect(store.allPluginIdsCount == 1)
        #expect(store.read(pluginId: "demo/a", key: "tok") == "secret-a")
        #expect(store.read(pluginId: "demo/orphan", key: "tok") == nil)
    }

    @Test func secretsResponderKeepsSecretsOfAPluginListedWithoutItsId() async {
        let store = PluginMemorySecretStore(["demo/a": ["tok": "secret-a"]])
        let responder = SecretsResponder(store: store)
        await withCheckedContinuation { done in
            responder.observePlugins([InstalledPlugin(state: .ready, id: "demo/a")]) { done.resume() }
        }

        // A broken manifest lists the same plugin without its id: no sweep may run.
        await withCheckedContinuation { done in
            responder.observePlugins([InstalledPlugin(state: .invalid, id: "", folder: "/tmp/a")]) {
                done.resume()
            }
        }
        #expect(store.allPluginIdsCount == 0)
        #expect(store.read(pluginId: "demo/a", key: "tok") == "secret-a")
    }

    @Test func secretsResponderSweepsAPluginRemovedWhileEveryEntryIsSettled() async {
        let store = PluginMemorySecretStore([
            "demo/a": ["tok": "secret-a"],
            "demo/b": ["tok": "secret-b"],
        ])
        let responder = SecretsResponder(store: store)
        await withCheckedContinuation { done in
            responder.observePlugins([
                InstalledPlugin(state: .ready, id: "demo/a"),
                InstalledPlugin(state: .off, id: "demo/b"),
            ]) { done.resume() }
        }

        await withCheckedContinuation { done in
            responder.observePlugins([InstalledPlugin(state: .ready, id: "demo/a")]) { done.resume() }
        }
        #expect(store.allPluginIdsCount == 1)
        #expect(store.read(pluginId: "demo/a", key: "tok") == "secret-a")
        #expect(store.read(pluginId: "demo/b", key: "tok") == nil)
    }

    @Test func secretsResponderDeliversSecretsOffMainThread() async {
        let store = PluginMemorySecretStore(["demo/a": ["api_key": "top-secret-1234"]])
        let responder = SecretsResponder(store: store)
        let core = FakeCore()
        core.state.withLock {
            $0.pluginSettingsById["demo/a"] = [
                PluginSetting(kind: .text, key: "prefix", title: "Prefix"),
                PluginSetting(kind: .secret, key: "api_key", title: "API Key"),
                PluginSetting(kind: .secret, key: "empty_key", title: "Empty"),
            ]
        }
        await withCheckedContinuation { done in
            responder.handleSecretsWanted(pluginId: "demo/a", core: core) { done.resume() }
        }
        let provided = core.state.withLock { $0.pluginSecretsProvided }
        #expect(provided.count == 2)
        #expect(provided[0].key == "api_key" && provided[0].value == "top-secret-1234")
        #expect(provided[1].key == "empty_key" && provided[1].value == "")
    }

    @Test @MainActor func pluginsSettingsModelSavesAllSettingKindsAndReviews() async {
        let core = FakeCore()
        let store = PluginMemorySecretStore()
        let responder = SecretsResponder(store: store)
        core.pluginCalls.withLock {
            $0.installed = [
                InstalledPlugin(state: .needsSetup, id: "demo/echo", name: "Echo", version: "1.0.0")
            ]
        }
        core.state.withLock {
            $0.pluginSettingsById["demo/echo"] = [
                PluginSetting(kind: .text, isRequired: true, isMissing: true, key: "greeting", title: "Greeting"),
                PluginSetting(kind: .number, key: "count", title: "Count"),
                PluginSetting(kind: .toggle, key: "loud", title: "Loud"),
                PluginSetting(kind: .choice, key: "mode", title: "Mode", choices: ["short", "long"]),
                PluginSetting(kind: .secret, key: "token", title: "Token"),
            ]
            $0.pluginReviewItems = [
                PluginReviewItem(part: .title, text: "Install \"Echo\"?"),
                PluginReviewItem(part: .id, text: "demo/echo"),
                PluginReviewItem(part: .hash, text: "blake3:abcd"),
                PluginReviewItem(part: .confirm, text: "Install"),
            ]
        }

        let model = PluginsSettingsModel(core: core, secretsResponder: responder)
        model.reload()
        #expect(model.selectedId == "demo/echo")
        #expect(model.settings.count == 5)

        model.saveTextSetting(pluginId: "demo/echo", key: "greeting", text: "Hello")
        model.saveNumberSetting(pluginId: "demo/echo", key: "count", text: "not-a-number")
        #expect(model.settingErrors["count"] != nil)
        model.saveNumberSetting(pluginId: "demo/echo", key: "count", text: "42")
        #expect(model.settingErrors["count"] == nil)
        model.saveToggleSetting(pluginId: "demo/echo", key: "loud", isOn: true)
        model.saveChoiceSetting(pluginId: "demo/echo", key: "mode", choice: "long")

        let writes = core.state.withLock { $0.pluginSettingWrites }
        #expect(writes.count == 4)
        #expect(writes[0] == ("demo/echo", "greeting", "\"Hello\""))
        #expect(writes[1] == ("demo/echo", "count", "42"))
        #expect(writes[2] == ("demo/echo", "loud", "true"))
        #expect(writes[3] == ("demo/echo", "mode", "\"long\""))

        model.beginReview(folderPath: "/tmp/echo")
        for _ in 0..<40 where model.review == nil {
            try? await Task.sleep(for: .milliseconds(10))
        }
        #expect(model.review?.hash == "blake3:abcd")
        model.confirmReview()
        for _ in 0..<40 where model.review != nil {
            try? await Task.sleep(for: .milliseconds(10))
        }
        let approved = core.state.withLock { $0.pluginApprovals }
        #expect(approved.count == 1)
        #expect(approved[0] == ("/tmp/echo", "blake3:abcd"))
    }

    @Test @MainActor func pluginStatusTextReturnsNilForNeedsSetupAndShowsOtherOS() {
        let needs = InstalledPlugin(state: .needsSetup, id: "a/b", detail: "Needs setup: API Token")
        #expect(LauncherController.pluginStatusText(for: needs) == nil)
        let other = InstalledPlugin(state: .otherOS, id: "a/c", detail: "Made for Windows")
        #expect(LauncherController.pluginStatusText(for: other) == "Made for Windows")
    }

    @Test @MainActor func storedSecretKeysReflectsStorePresenceWithoutReadingPayload() async {
        let core = FakeCore()
        let store = PluginMemorySecretStore(["demo/echo": ["token": "already-stored"]])
        let responder = SecretsResponder(store: store)
        core.pluginCalls.withLock {
            $0.installed = [InstalledPlugin(state: .ready, id: "demo/echo", name: "Echo")]
        }
        core.state.withLock {
            $0.pluginSettingsById["demo/echo"] = [
                PluginSetting(kind: .secret, key: "token", title: "Token"),
                PluginSetting(kind: .secret, key: "other", title: "Other"),
            ]
        }
        let model = PluginsSettingsModel(core: core, secretsResponder: responder)
        model.reload()
        for _ in 0..<40 where !model.storedSecretKeys.contains("token") {
            try? await Task.sleep(for: .milliseconds(10))
        }
        #expect(model.storedSecretKeys == ["token"])
        #expect(store.readCount == 0)
    }

    @Test @MainActor func dismissingGitFetchSheetMidFetchDropsResult() async {
        let core = FakeCore()
        let started = Mutex<Bool>(false)
        let release = DispatchSemaphore(value: 0)
        core.state.withLock {
            $0.pluginReviewItems = [
                PluginReviewItem(part: .title, text: "Install \"Echo\"?"),
                PluginReviewItem(part: .id, text: "demo/echo"),
                PluginReviewItem(part: .hash, text: "blake3:abcd"),
                PluginReviewItem(part: .confirm, text: "Install"),
            ]
            $0.pluginGitFetchHook = { _ in
                started.withLock { $0 = true }
                release.wait()
                return "/tmp/staged-git"
            }
        }
        let model = PluginsSettingsModel(core: core)
        model.openGitFetchSheet()
        model.gitURL = "https://example.com/demo/echo.git"
        model.fetchGitRepository()

        for _ in 0..<200 where !started.withLock({ $0 }) {
            try? await Task.sleep(for: .milliseconds(10))
        }
        #expect(started.withLock { $0 })

        // Dismiss the sheet while git fetch is still in flight.
        model.isGitFetchOpen = false
        release.signal()

        for _ in 0..<40 where model.isGitFetching {
            try? await Task.sleep(for: .milliseconds(10))
        }
        try? await Task.sleep(for: .milliseconds(50))
        #expect(!model.isGitFetching)
        #expect(model.review == nil)

        // An update check initiated outside the sheet still opens the review sheet.
        core.state.withLock {
            $0.pluginGitFetchHook = nil
            $0.pluginGitFetchResult = "/tmp/staged-update"
        }
        model.fetchGitRepository(url: "https://example.com/demo/echo.git")
        for _ in 0..<40 where model.review == nil {
            try? await Task.sleep(for: .milliseconds(10))
        }
        #expect(model.review?.folderPath == "/tmp/staged-update")
    }
}
