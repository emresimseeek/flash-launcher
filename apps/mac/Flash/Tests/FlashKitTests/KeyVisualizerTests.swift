import AppKit
import Foundation
import Testing

@testable import FlashKit

@Suite("Privacy-First Keystroke & Shortcut Visualizer HUD")
@MainActor
struct KeyVisualizerTests {
    @Test func defaultsOffInShortcutsOnlyModeAndSuppressesPlainTyping() {
        let model = KeyVisualizerModel()
        #expect(!model.isEnabled)
        #expect(model.mode == .shortcutsOnly)
        #expect(!model.hasVisibleContent)
        #expect(model.summaryText == "Key HUD \u{00B7} Off")

        // While disabled, even shortcuts are ignored.
        let cmdC = KeystrokeInput(keyName: "C", command: true)
        #expect(!model.recordKey(cmdC, context: KeyVisualizerContext(), nowMs: 1_000))
        #expect(model.capsules.isEmpty)

        // Enable in default shortcutsOnly mode.
        model.setEnabled(true)
        #expect(model.summaryText == "Key HUD \u{00B7} Shortcuts Only")

        // Plain typing and Shift+letter are strictly suppressed in shortcutsOnly mode.
        let plainA = KeystrokeInput(keyName: "A")
        let shiftA = KeystrokeInput(keyName: "A", shift: true)
        #expect(!model.recordKey(plainA, context: KeyVisualizerContext(), nowMs: 1_000))
        #expect(!model.recordKey(shiftA, context: KeyVisualizerContext(), nowMs: 1_050))
        #expect(model.capsules.isEmpty)

        // Modifier shortcuts and special keys ARE recorded.
        #expect(model.recordKey(cmdC, context: KeyVisualizerContext(), nowMs: 1_100))
        #expect(
            model.recordKey(
                KeystrokeInput(keyName: "P", command: true, shift: true),
                context: KeyVisualizerContext(),
                nowMs: 1_150
            )
        )
        #expect(
            model.recordKey(
                KeystrokeInput(keyName: "Esc", isSpecialKey: true),
                context: KeyVisualizerContext(),
                nowMs: 1_200
            )
        )
        #expect(model.capsules.map { $0.formatDisplay() } == ["\u{2318}C", "\u{21E7}\u{2318}P", "Esc"])
    }

    @Test func doublePrivacyShieldMasksSecureInputAndSensitiveAppsEvenInAllKeysMode() {
        let model = KeyVisualizerModel()
        model.setEnabled(true)
        model.setMode(.allKeys)

        // Plain printable keys work in normal apps under allKeys mode.
        let normalCtx = KeyVisualizerContext(
            isSecureInputActive: false,
            frontAppName: "TextEdit",
            frontAppBundleID: "com.apple.TextEdit",
            windowTitle: "Notes.txt"
        )
        #expect(model.recordKey(KeystrokeInput(keyName: "H"), context: normalCtx, nowMs: 1_000))
        #expect(model.capsules.map { $0.formatDisplay() } == ["H"])

        // Shield 1: macOS Secure Event Input wipes capsules immediately and shows [Protected].
        let secureCtx = KeyVisualizerContext(isSecureInputActive: true, frontAppName: "Terminal")
        #expect(KeyVisualizerModel.isSensitiveContext(secureCtx))
        #expect(model.recordKey(KeystrokeInput(keyName: "S"), context: secureCtx, nowMs: 1_100))
        #expect(model.capsules.isEmpty)
        #expect(model.isProtectedActive)
        #expect(model.hasVisibleContent)
        #expect(model.summaryText == "Key HUD \u{00B7} All Keys \u{00B7} [Protected]")

        // Shield 2: password managers, private browsing, credentials, and sudo windows all mask input.
        let sensitiveContexts: [KeyVisualizerContext] = [
            KeyVisualizerContext(frontAppName: "1Password"),
            KeyVisualizerContext(frontAppName: "Bitwarden"),
            KeyVisualizerContext(frontAppName: "Keychain Access"),
            KeyVisualizerContext(frontAppBundleID: "org.keepassxc.keepassxc"),
            KeyVisualizerContext(frontAppName: "Safari", windowTitle: "Private Browsing"),
            KeyVisualizerContext(frontAppName: "Google Chrome", windowTitle: "Incognito Tab"),
            KeyVisualizerContext(frontAppName: "System Settings", windowTitle: "Enter Password"),
            KeyVisualizerContext(frontAppName: "Web", windowTitle: "Sign in to Account"),
            KeyVisualizerContext(frontAppName: "Terminal", windowTitle: "sudo -i"),
            KeyVisualizerContext(frontAppName: "Helper", windowTitle: "Credential Prompt"),
        ]
        for (idx, ctx) in sensitiveContexts.enumerated() {
            #expect(KeyVisualizerModel.isSensitiveContext(ctx))
            let t = Int64(2_000 + idx * 10)
            #expect(model.recordKey(KeystrokeInput(keyName: "X"), context: ctx, nowMs: t))
            #expect(model.capsules.isEmpty)
            #expect(model.isProtectedActive)
        }
    }

    @Test func mergesConsecutiveRepeatsCapsAtFourCapsulesAndPrunesAfter1600Ms() {
        let model = KeyVisualizerModel()
        model.setEnabled(true)

        let cmdC = KeystrokeInput(keyName: "C", command: true)
        #expect(model.recordKey(cmdC, context: KeyVisualizerContext(), nowMs: 1_000))
        #expect(model.recordKey(cmdC, context: KeyVisualizerContext(), nowMs: 1_100))
        #expect(model.recordKey(cmdC, context: KeyVisualizerContext(), nowMs: 1_200))
        #expect(model.capsules.count == 1)
        #expect(model.capsules[0].repeatCount == 3)
        #expect(model.capsules[0].formatDisplay() == "\u{2318}C \u{00D7}3")

        // Push 4 more distinct shortcuts -> max 4 capsules retained (oldest dropped).
        let keys = ["V", "X", "Z", "S"]
        for (offset, key) in keys.enumerated() {
            let input = KeystrokeInput(keyName: key, command: true)
            #expect(model.recordKey(input, context: KeyVisualizerContext(), nowMs: Int64(1_300 + offset * 100)))
        }
        #expect(model.capsules.count == KeyVisualizerMetrics.maxCapsules)
        #expect(model.capsules.map { $0.formatDisplay() } == ["\u{2318}V", "\u{2318}X", "\u{2318}Z", "\u{2318}S"])

        // Last capsule was seen at 1_600 ms; 1_599 ms later (3_199 ms) it is still alive while older ones expired.
        #expect(model.pruneExpired(nowMs: 3_199))
        #expect(model.capsules.map { $0.formatDisplay() } == ["\u{2318}S"])

        // At 3_200 ms (exactly 1_600 ms after 1_600 ms), last capsule expires cleanly.
        #expect(model.pruneExpired(nowMs: 3_200))
        #expect(model.capsules.isEmpty)
        #expect(!model.hasVisibleContent)

        // [Protected] shield also expires after 1_600 ms.
        #expect(
            model.recordKey(
                cmdC,
                context: KeyVisualizerContext(isSecureInputActive: true),
                nowMs: 5_000
            )
        )
        #expect(model.isProtectedActive)
        #expect(!model.pruneExpired(nowMs: 6_599))
        #expect(model.isProtectedActive)
        #expect(model.pruneExpired(nowMs: 6_600))
        #expect(!model.isProtectedActive)
    }

    @Test func controllerEnforcesPermissionFailurePrivacySafeLogsAndWipeOnDisable() {
        let driver = RecordingKeyVisualizerDriver()
        let log = RecordingLogSink()
        var clockMs: Int64 = 10_000
        var statuses: [String] = []

        let controller = KeyVisualizerController(
            driver: driver,
            nowMs: { clockMs },
            log: log
        )
        controller.onStatus = { statuses.append($0) }

        // Without Accessibility permission, enable fails quietly without starting monitors.
        driver.canStart = false
        #expect(!controller.enable())
        #expect(!controller.isEnabled)
        #expect(!driver.isMonitoring)
        #expect(statuses.last?.contains("Accessibility") == true)

        // With permission granted, enable starts monitoring in shortcutsOnly mode.
        driver.canStart = true
        #expect(controller.toggle())
        #expect(controller.isEnabled)
        #expect(driver.isMonitoring)

        driver.simulateKeystroke(KeystrokeInput(keyName: "K", command: true))
        #expect(driver.isPanelShown)
        #expect(controller.model.capsules.map { $0.formatDisplay() } == ["\u{2318}K"])

        // Advance past 1_600 ms and tick expiry -> panel hides cleanly.
        clockMs += KeyVisualizerMetrics.fadeDurationMs
        driver.simulateExpiryTick()
        #expect(!driver.isPanelShown)
        #expect(controller.model.capsules.isEmpty)

        // Switch mode to allKeys and feed a secret in 1Password -> masked and never logged.
        #expect(controller.toggleMode() == .allKeys)
        driver.simulateKeystroke(
            KeystrokeInput(keyName: "SECRETKEY"),
            context: KeyVisualizerContext(frontAppName: "1Password")
        )
        #expect(controller.model.isProtectedActive)
        #expect(driver.isPanelShown)

        // Disable stops monitoring and wipes RAM state immediately.
        #expect(!controller.toggle())
        #expect(!controller.isEnabled)
        #expect(!driver.isMonitoring)
        #expect(!driver.isPanelShown)
        #expect(controller.model.capsules.isEmpty)
        #expect(!controller.model.isProtectedActive)

        // Privacy audit: no keystroke, combo, or app name ever appears in logs.
        for line in log.lines {
            #expect(!line.contains("SECRETKEY"))
            #expect(!line.contains("\u{2318}K"))
            #expect(!line.contains("1Password"))
        }
    }

    @Test func eventMapperLiveClickThroughPanelPropertiesAndCleanTeardown() throws {
        // Key event mapping for special keys and printable shortcuts.
        let esc = try #require(
            KeyVisualizerEventMapper.map(keyCode: 53, modifierFlags: [], charactersIgnoringModifiers: "\u{1B}")
        )
        #expect(esc == KeystrokeInput(keyName: "Esc", isSpecialKey: true))

        let f5 = try #require(
            KeyVisualizerEventMapper.map(keyCode: 96, modifierFlags: [.command], charactersIgnoringModifiers: nil)
        )
        #expect(f5 == KeystrokeInput(keyName: "F5", command: true, isSpecialKey: true))

        let cmdShiftP = try #require(
            KeyVisualizerEventMapper.map(
                keyCode: 35,
                modifierFlags: [.command, .shift],
                charactersIgnoringModifiers: "p"
            )
        )
        #expect(cmdShiftP == KeystrokeInput(keyName: "P", command: true, shift: true, isSpecialKey: false))
        #expect(KeyVisualizerModel.formatCombo(cmdShiftP) == "\u{21E7}\u{2318}P")

        // Untrusted Accessibility check returns false silently with zero monitors/panels/timers.
        let visible = NSRect(x: 0, y: 0, width: 1440, height: 900)
        var trusted = false
        let driver = LiveKeyVisualizerDriver(
            accessibilityCheck: { trusted },
            secureInputCheck: { false },
            screenFrameProvider: { visible },
            ordersOnScreen: false,
            installsSystemMonitors: false,
            startsTimer: false
        )
        defer { driver.stopMonitoring() }

        #expect(!driver.startMonitoring())
        #expect(driver.panel == nil)
        #expect(!driver.hasActiveTimer)
        #expect(!driver.hasSystemMonitors)

        // Once trusted, monitoring starts and lazy panel is click-through, non-activating, bottom-center.
        trusted = true
        #expect(driver.startMonitoring())
        #expect(driver.isMonitoring)
        #expect(driver.panel == nil)

        let capsuleSnapshot = KeyVisualizerSnapshot(
            isEnabled: true,
            mode: .shortcutsOnly,
            isProtectedActive: false,
            capsules: [KeyCapsule(keyLabel: "\u{2318}C", repeatCount: 2, lastSeenMs: 1_000)]
        )
        driver.render(snapshot: capsuleSnapshot)
        let panel = try #require(driver.panel)
        #expect(driver.isPanelShown)
        #expect(panel.ignoresMouseEvents)
        #expect(!panel.canBecomeKey)
        #expect(!panel.canBecomeMain)
        #expect(panel.isFloatingPanel)
        #expect(panel.level == .floating)
        #expect(!panel.isMovable)
        #expect(panel.collectionBehavior.contains(.canJoinAllSpaces))
        #expect(panel.collectionBehavior.contains(.fullScreenAuxiliary))
        #expect(panel.collectionBehavior.contains(.stationary))
        #expect(panel.collectionBehavior.contains(.ignoresCycle))
        #expect(panel.renderedPillLabels == ["\u{2318}C \u{00D7}2"])

        let expectedFrame = KeyVisualizerModel.bottomCenterFrame(in: visible)
        #expect(expectedFrame.width == KeyVisualizerMetrics.hudWidth)
        #expect(expectedFrame.height == KeyVisualizerMetrics.hudHeight)
        #expect(expectedFrame.origin.y == KeyVisualizerMetrics.bottomMargin)
        #expect(expectedFrame.origin.x == ((visible.width - expectedFrame.width) / 2).rounded())

        // Protected snapshot renders only [Protected].
        let protectedSnapshot = KeyVisualizerSnapshot(
            isEnabled: true,
            mode: .allKeys,
            isProtectedActive: true,
            capsules: []
        )
        driver.render(snapshot: protectedSnapshot)
        #expect(panel.renderedPillLabels == [KeyVisualizerModel.protectedBadge])

        // Teardown releases panel, monitors, and timers completely.
        driver.stopMonitoring()
        #expect(!driver.isMonitoring)
        #expect(!driver.isPanelShown)
        #expect(driver.panel == nil)
        #expect(!driver.hasActiveTimer)
        #expect(!driver.hasSystemMonitors)
    }

    @Test func appDelegateWiresKeyVisualizerCommandsMenuAndShutdownCleanup() throws {
        let scratch = Scratch("key-visualizer-delegate")
        let timingURL = scratch.url.appending(path: "timing.log")
        let harness = DelegateHarness(scratch: scratch)
        harness.services.arguments = [
            "Flash",
            "--data-dir", scratch.sub("data"),
            "--cache-dir", scratch.sub("cache"),
            "--timing-file", timingURL.path(percentEncoded: false),
            "--system-runner", "record",
            "--settings-store", "memory",
            "--secret-store", "memory",
            "--no-login-item",
            "--watchers", "off",
        ]
        let delegate = harness.start()
        defer { delegate.shutdown() }

        let visualizer = try #require(delegate.keyVisualizer)
        #expect(!visualizer.isEnabled)
        #expect(!delegate.model.isKeyVisualizerEnabled)
        #expect(delegate.model.keyVisualizerMode == .shortcutsOnly)

        // Toggle on and switch mode through Flash commands.
        delegate.runFlashCommand("key_visualizer")
        #expect(visualizer.isEnabled)
        #expect(delegate.model.isKeyVisualizerEnabled)

        delegate.runFlashCommand("key_visualizer_mode")
        #expect(visualizer.mode == .allKeys)
        #expect(delegate.model.keyVisualizerMode == .allKeys)

        // Menu action toggles mode back to shortcutsOnly.
        delegate.menuActions.toggleKeyVisualizerMode()
        #expect(visualizer.mode == .shortcutsOnly)
        #expect(delegate.model.keyVisualizerMode == .shortcutsOnly)

        // Shutdown disables visualizer and clears references cleanly.
        delegate.shutdown()
        #expect(delegate.keyVisualizer == nil)
        #expect(!delegate.model.isKeyVisualizerEnabled)
        #expect(!visualizer.isEnabled)
    }

    @Test func optionTypesTextSoShortcutsOnlyHidesOptionWithPrintableKeys() {
        let model = KeyVisualizerModel()
        model.setEnabled(true)
        let clean = KeyVisualizerContext()

        // Option+L is @ and Shift+Option+7 is a backslash on a German layout: typed text, not shortcuts.
        #expect(!model.recordKey(KeystrokeInput(keyName: "L", option: true), context: clean, nowMs: 1_000))
        let shiftOption7 = KeystrokeInput(keyName: "7", option: true, shift: true)
        #expect(!model.recordKey(shiftOption7, context: clean, nowMs: 1_010))
        #expect(model.capsules.isEmpty)

        // Option still counts on special keys, and Command or Control make any key a shortcut.
        let optionLeft = KeystrokeInput(keyName: "\u{2190}", option: true, isSpecialKey: true)
        let controlOptionL = KeystrokeInput(keyName: "L", option: true, control: true)
        let commandOptionL = KeystrokeInput(keyName: "L", command: true, option: true)
        #expect(model.recordKey(optionLeft, context: clean, nowMs: 1_020))
        #expect(model.recordKey(controlOptionL, context: clean, nowMs: 1_030))
        #expect(model.recordKey(commandOptionL, context: clean, nowMs: 1_040))
        #expect(
            model.capsules.map { $0.formatDisplay() } == ["\u{2325}\u{2190}", "\u{2303}\u{2325}L", "\u{2325}\u{2318}L"]
        )
    }

    @Test func allKeysModeStillShowsOptionCombos() {
        let model = KeyVisualizerModel()
        model.setEnabled(true)
        model.setMode(.allKeys)

        let optionL = KeystrokeInput(keyName: "L", option: true)
        let shiftOption7 = KeystrokeInput(keyName: "7", option: true, shift: true)
        #expect(model.recordKey(optionL, context: KeyVisualizerContext(), nowMs: 1_000))
        #expect(model.recordKey(shiftOption7, context: KeyVisualizerContext(), nowMs: 1_010))
        #expect(model.capsules.map { $0.formatDisplay() } == ["\u{2325}L", "\u{2325}\u{21E7}7"])
    }

    @Test func titleFoldingDropsCaseAccentsAndSeparators() {
        #expect(KeyVisualizerModel.foldForMatching("Sign-In") == "sign in")
        #expect(KeyVisualizerModel.foldForMatching("  G\u{0130}R\u{0130}\u{015E}  YAP! ") == "giris yap")
        #expect(KeyVisualizerModel.foldForMatching("\u{0131}I") == "ii")
    }

    @Test func sensitiveTitlesMatchInTurkishAndEnglish() {
        let titles = [
            "Sign-In | Example",
            "SIGN IN",
            "GİRİŞ YAP",
            "Oturum aç",
            "ŞİFRE",
            "Parola değiştir",
            "sudo -i",
            "Mot de passe",
            "Iniciar sesión",
            "Contraseña",
        ]
        for title in titles {
            #expect(KeyVisualizerModel.isSensitiveText(title))
        }
        #expect(!KeyVisualizerModel.isSensitiveText("Notes.txt"))
        #expect(!KeyVisualizerModel.isSensitiveText("Project Plan"))
    }

    @Test func otherAppKeyWaitsForAFocusReadThatStartedAfterIt() {
        let reader = HeldFocusReader()
        let driver = Self.headlessDriver(reader: reader)
        let controller = KeyVisualizerController(driver: driver, nowMs: { 1_000 })
        defer { controller.shutdown() }
        #expect(controller.enable())
        controller.setMode(.allKeys)

        driver.receiveOtherAppKeystroke(KeystrokeInput(keyName: "H"))
        driver.receiveOtherAppKeystroke(KeystrokeInput(keyName: "I"))
        #expect(controller.model.capsules.isEmpty)
        #expect(reader.pendingCount == 1)

        // The first read covers only "H"; "I" arrived while it was running and waits for its own read.
        reader.answer(.readable(isSecureField: false, windowTitle: "Notes.txt"))
        #expect(controller.model.capsules.map { $0.formatDisplay() } == ["H"])
        #expect(reader.pendingCount == 1)
        #expect(reader.askedPids == [Self.frontPid, Self.frontPid])

        reader.answer(.readable(isSecureField: true, windowTitle: nil))
        #expect(controller.model.capsules.isEmpty)
        #expect(controller.model.isProtectedActive)
    }

    @Test func keyTypedIntoAPasswordManagerStaysShieldedAfterTheUserLeavesIt() {
        let reader = HeldFocusReader()
        var front: FrontApp? = Self.passwordManager
        let driver = Self.headlessDriver(reader: reader, frontApp: { front })
        let controller = KeyVisualizerController(driver: driver, nowMs: { 1_000 })
        defer { controller.shutdown() }
        #expect(controller.enable())
        controller.setMode(.allKeys)

        driver.receiveOtherAppKeystroke(KeystrokeInput(keyName: "H"))
        driver.receiveOtherAppKeystroke(KeystrokeInput(keyName: "I"))
        front = Self.editor

        reader.answer(.readable(isSecureField: false, windowTitle: nil))
        #expect(controller.model.isProtectedActive)
        #expect(reader.askedPids == [Self.passwordManager.pid, Self.frontPid])

        // The second read finds the editor's clean field, but "I" went into the password manager.
        reader.answer(.readable(isSecureField: false, windowTitle: "Notes.txt"))
        #expect(controller.model.capsules.isEmpty)
        #expect(controller.model.isProtectedActive)
    }

    @Test func keyQueuedDuringASensitiveReadKeepsItsShield() {
        let reader = HeldFocusReader()
        let driver = Self.headlessDriver(reader: reader)
        let controller = KeyVisualizerController(driver: driver, nowMs: { 1_000 })
        defer { controller.shutdown() }
        #expect(controller.enable())
        controller.setMode(.allKeys)

        driver.receiveOtherAppKeystroke(KeystrokeInput(keyName: "H"))
        driver.receiveOtherAppKeystroke(KeystrokeInput(keyName: "I"))
        reader.answer(.readable(isSecureField: true, windowTitle: nil))
        #expect(controller.model.isProtectedActive)

        // Focus left the password field before the second read, which must not unmask "I".
        reader.answer(.readable(isSecureField: false, windowTitle: "Notes.txt"))
        #expect(controller.model.capsules.isEmpty)
        #expect(controller.model.isProtectedActive)
    }

    @Test func secureInputOnWhenAKeyArrivesShieldsItAfterSecureInputEnds() {
        let reader = HeldFocusReader()
        var secureInput = false
        let driver = Self.headlessDriver(reader: reader, secureInputCheck: { secureInput })
        let controller = KeyVisualizerController(driver: driver, nowMs: { 1_000 })
        defer { controller.shutdown() }
        #expect(controller.enable())
        controller.setMode(.allKeys)

        driver.receiveOtherAppKeystroke(KeystrokeInput(keyName: "H"))
        secureInput = true
        driver.receiveOtherAppKeystroke(KeystrokeInput(keyName: "I"))
        secureInput = false

        reader.answer(.readable(isSecureField: false, windowTitle: "Notes.txt"))
        #expect(controller.model.capsules.map { $0.formatDisplay() } == ["H"])
        reader.answer(.readable(isSecureField: false, windowTitle: "Notes.txt"))
        #expect(controller.model.capsules.isEmpty)
        #expect(controller.model.isProtectedActive)
    }

    @Test func keyTypedIntoAnotherAppDuringAReadIsShielded() {
        let reader = HeldFocusReader()
        var front: FrontApp? = Self.editor
        let driver = Self.headlessDriver(reader: reader, frontApp: { front })
        let controller = KeyVisualizerController(driver: driver, nowMs: { 1_000 })
        defer { controller.shutdown() }
        #expect(controller.enable())
        controller.setMode(.allKeys)

        driver.receiveOtherAppKeystroke(KeystrokeInput(keyName: "H"))
        front = Self.mail
        driver.receiveOtherAppKeystroke(KeystrokeInput(keyName: "I"))

        // The running read looked only at the editor, so nothing has judged the field "I" went to.
        reader.answer(.readable(isSecureField: false, windowTitle: "Notes.txt"))
        #expect(controller.model.capsules.map { $0.formatDisplay() } == ["H"])
        #expect(reader.askedPids == [Self.frontPid, Self.mail.pid])
        reader.answer(.readable(isSecureField: false, windowTitle: "Inbox"))
        #expect(controller.model.capsules.isEmpty)
        #expect(controller.model.isProtectedActive)
    }

    @Test func unreadableFocusShieldsEvenShortcuts() {
        let reader = HeldFocusReader()
        let driver = Self.headlessDriver(reader: reader)
        let controller = KeyVisualizerController(driver: driver, nowMs: { 1_000 })
        defer { controller.shutdown() }
        #expect(controller.enable())

        driver.receiveOtherAppKeystroke(KeystrokeInput(keyName: "C", command: true))
        reader.answer(.unreadable)
        #expect(controller.model.capsules.isEmpty)
        #expect(controller.model.isProtectedActive)
    }

    @Test func frontAppWindowTitleFromAccessibilityShieldsKeys() {
        let reader = HeldFocusReader()
        let driver = Self.headlessDriver(reader: reader)
        let controller = KeyVisualizerController(driver: driver, nowMs: { 1_000 })
        defer { controller.shutdown() }
        #expect(controller.enable())
        controller.setMode(.allKeys)

        driver.receiveOtherAppKeystroke(KeystrokeInput(keyName: "S"))
        reader.answer(.readable(isSecureField: false, windowTitle: "G\u{0130}R\u{0130}\u{015E} YAP - Example"))
        #expect(controller.model.capsules.isEmpty)
        #expect(controller.model.isProtectedActive)
    }

    @Test func missingFrontAppShieldsWithoutAskingForFocus() {
        let reader = HeldFocusReader()
        let driver = Self.headlessDriver(reader: reader, frontApp: { nil })
        let controller = KeyVisualizerController(driver: driver, nowMs: { 1_000 })
        defer { controller.shutdown() }
        #expect(controller.enable())

        driver.receiveOtherAppKeystroke(KeystrokeInput(keyName: "C", command: true))
        #expect(reader.pendingCount == 0)
        #expect(controller.model.isProtectedActive)
    }

    @Test func focusAnswerArrivingAfterStopIsDropped() {
        let reader = HeldFocusReader()
        let driver = Self.headlessDriver(reader: reader)
        var delivered: [String] = []
        driver.onKeystroke = { input, _ in delivered.append(input.keyName) }
        defer { driver.stopMonitoring() }
        #expect(driver.startMonitoring())

        driver.receiveOtherAppKeystroke(KeystrokeInput(keyName: "A"))
        driver.stopMonitoring()
        #expect(driver.startMonitoring())
        driver.receiveOtherAppKeystroke(KeystrokeInput(keyName: "B"))
        #expect(reader.pendingCount == 2)

        reader.answer(.readable(isSecureField: false, windowTitle: nil))
        #expect(delivered.isEmpty)
        reader.answer(.readable(isSecureField: false, windowTitle: nil))
        #expect(delivered == ["B"])
    }

    @Test func ownPasswordFieldKeysAreShieldedWithoutReadingTheFrontApp() {
        let reader = HeldFocusReader()
        var auditing = true
        let driver = Self.headlessDriver(reader: reader, ownFieldIsSensitive: { auditing })
        let controller = KeyVisualizerController(driver: driver, nowMs: { 1_000 })
        defer { controller.shutdown() }
        #expect(controller.enable())
        controller.setMode(.allKeys)

        driver.receiveOwnKeystroke(KeystrokeInput(keyName: "P"))
        #expect(reader.pendingCount == 0)
        #expect(controller.model.capsules.isEmpty)
        #expect(controller.model.isProtectedActive)

        auditing = false
        driver.receiveOwnKeystroke(KeystrokeInput(keyName: "Q"))
        #expect(controller.model.capsules.map { $0.formatDisplay() } == ["Q"])
    }

    @Test func secureTextFieldIsASecureResponder() {
        #expect(LiveKeyVisualizerDriver.isSecureResponder(NSSecureTextField()))
        #expect(!LiveKeyVisualizerDriver.isSecureResponder(NSTextField()))
        #expect(!LiveKeyVisualizerDriver.isSecureResponder(nil))
    }

    @Test func expiryTimerRunsOnlyWhileTheHudShowsSomething() {
        var clockMs: Int64 = 10_000
        let driver = Self.headlessDriver(reader: HeldFocusReader(), startsTimer: true)
        let controller = KeyVisualizerController(driver: driver, nowMs: { clockMs })
        defer { controller.shutdown() }

        #expect(controller.enable())
        #expect(!driver.hasActiveTimer)

        let commandK = KeystrokeInput(keyName: "K", command: true)
        controller.handleKeystroke(commandK, context: KeyVisualizerContext())
        #expect(driver.hasActiveTimer)

        clockMs += KeyVisualizerMetrics.fadeDurationMs
        controller.tickExpiry()
        #expect(!driver.isPanelShown)
        #expect(!driver.hasActiveTimer)

        controller.handleKeystroke(commandK, context: KeyVisualizerContext())
        #expect(driver.hasActiveTimer)
        controller.disable()
        #expect(!driver.hasActiveTimer)
    }

    private static let frontPid: pid_t = 4_242
    private static let editor = FrontApp(pid: frontPid, name: "Editor", bundleID: "com.example.editor")
    private static let passwordManager = FrontApp(pid: 7_007, name: "1Password", bundleID: "com.1password.1password")
    private static let mail = FrontApp(pid: 5_151, name: "Mail", bundleID: "com.apple.mail")

    private static func headlessDriver(
        reader: HeldFocusReader,
        frontApp: @escaping @MainActor () -> FrontApp? = { KeyVisualizerTests.editor },
        secureInputCheck: @escaping @MainActor () -> Bool = { false },
        ownFieldIsSensitive: @escaping @MainActor () -> Bool = { false },
        startsTimer: Bool = false
    ) -> LiveKeyVisualizerDriver {
        LiveKeyVisualizerDriver(
            accessibilityCheck: { true },
            secureInputCheck: secureInputCheck,
            frontApp: frontApp,
            focusReader: reader,
            ownFieldIsSensitive: ownFieldIsSensitive,
            screenFrameProvider: { NSRect(x: 0, y: 0, width: 1440, height: 900) },
            ordersOnScreen: false,
            installsSystemMonitors: false,
            startsTimer: startsTimer
        )
    }
}

/// Holds every focus read until the test answers it, oldest first.
@MainActor
private final class HeldFocusReader: KeyVisualizerFocusReader {
    private(set) var askedPids: [pid_t] = []
    private var pending: [@MainActor (KeyVisualizerFocusReading) -> Void] = []

    var pendingCount: Int {
        pending.count
    }

    func read(pid: pid_t, done: @escaping @MainActor (KeyVisualizerFocusReading) -> Void) {
        askedPids.append(pid)
        pending.append(done)
    }

    func answer(_ reading: KeyVisualizerFocusReading) {
        let done = pending.removeFirst()
        done(reading)
    }
}
