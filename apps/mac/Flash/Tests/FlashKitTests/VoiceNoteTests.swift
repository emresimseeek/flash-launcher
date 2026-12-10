import AVFAudio
import AppKit
import Foundation
import Speech
import Testing

@testable import FlashKit

@Suite("Local Voice Note & Offline On-Device Dictation HUD")
@MainActor
struct VoiceNoteTests {
    @Test func idleListeningPartialFinalizedSavedAndStopFullFlow() throws {
        let store = MemoryVoiceNoteStore()
        let driver = RecordingVoiceNoteDriver()
        let controller = VoiceNoteController(store: store, driver: driver)

        #expect(controller.model.state == .idle)
        #expect(!driver.isListeningActive)

        controller.show()
        #expect(controller.isShown)
        #expect(!driver.isListeningActive)

        controller.startListening()
        #expect(controller.model.state == .listening)
        #expect(driver.isListeningActive)
        #expect(driver.startListeningCalls == 1)

        // Live partial hypothesis updates transcript without committing yet.
        driver.simulatePartial("Review sprint milestones")
        #expect(controller.model.partialText == "Review sprint milestones")
        #expect(controller.model.committedText.isEmpty)
        #expect(controller.model.liveTranscript == "Review sprint milestones")

        // Finalized segment commits cleanly and clears partial.
        driver.simulateFinal("Review sprint milestones.")
        #expect(controller.model.committedText == "Review sprint milestones.")
        #expect(controller.model.partialText.isEmpty)

        // Partial text still in flight when user stops is promoted so nothing is lost.
        driver.simulatePartial("Ship release candidate")
        controller.stopListening()
        #expect(controller.model.state == .idle)
        #expect(!driver.isListeningActive)
        #expect(controller.model.liveTranscript == "Review sprint milestones. Ship release candidate")

        controller.copyTranscript()
        #expect(driver.copiedTexts == ["Review sprint milestones. Ship release candidate"])

        let saved = try #require(controller.saveCurrentNote())
        #expect(saved.text == "Review sprint milestones. Ship release candidate")
        #expect(controller.model.notes.count == 1)
        #expect(controller.model.liveTranscript.isEmpty)
        #expect(store.storedNotes.count == 1)
        #expect(store.saveCount == 1)

        controller.copyNote(id: saved.id)
        #expect(driver.copiedTexts.last == saved.text)

        controller.deleteNote(id: saved.id)
        #expect(controller.model.notes.isEmpty)
        #expect(store.storedNotes.isEmpty)
    }

    @Test func permissionRequiredAndOnDeviceUnavailableNeverStartMicrophone() {
        let driver = RecordingVoiceNoteDriver()
        let controller = VoiceNoteController(driver: driver)
        controller.show()

        driver.simulatedAvailability = .permissionRequired
        controller.startListening()
        #expect(controller.model.state == .permissionRequired)
        #expect(!driver.isListeningActive)
        #expect(driver.startListeningCalls == 0)

        controller.openPrivacySettings()
        #expect(driver.openSettingsCalls == 1)

        // When on-device recognition is unavailable, audio is never sent to cloud and mic never starts.
        driver.simulatedAvailability = .onDeviceUnavailable
        controller.startListening()
        #expect(controller.model.state == .unavailable)
        #expect(!driver.isListeningActive)
        #expect(driver.startListeningCalls == 0)
    }

    @Test func atomicFileVoiceNoteStoreCorruptQuarantineAndFiftyNoteCap() throws {
        let scratch = Scratch("voice-note-store")
        let fileURL = scratch.url.appending(path: VoiceNoteMetrics.storeFileName)
        let store = FileVoiceNoteStore(fileURL: fileURL)

        // Save 55 notes -> capped strictly at 50 newest-first on disk and reload.
        let model = VoiceNoteModel()
        let baseDate = Date(timeIntervalSince1970: 1_765_000_000)
        for idx in 1...55 {
            model.enterListening()
            model.commitFinalSegment("Voice note entry \(idx)")
            model.stopListening()
            _ = model.saveCurrentNote(now: baseDate.addingTimeInterval(TimeInterval(idx)))
        }
        #expect(model.notes.count == VoiceNoteMetrics.maxNotes)
        #expect(model.notes.first?.text == "Voice note entry 55")
        #expect(model.notes.last?.text == "Voice note entry 6")

        store.save(model.notes)
        let reloaded = store.load()
        #expect(reloaded.count == VoiceNoteMetrics.maxNotes)
        #expect(reloaded.first?.text == "Voice note entry 55")

        // Corrupt JSON triggers `.corrupt` quarantine recovery and returns empty cleanly.
        let brokenJSON = "{ not valid json !!"
        try Data(brokenJSON.utf8).write(to: fileURL, options: [.atomic])
        let recovered = store.load()
        #expect(recovered.isEmpty)

        let corruptURL = URL(fileURLWithPath: fileURL.path(percentEncoded: false) + VoiceNoteMetrics.corruptFileSuffix)
        #expect(FileManager.default.fileExists(atPath: corruptURL.path(percentEncoded: false)))
        #expect(!FileManager.default.fileExists(atPath: fileURL.path(percentEncoded: false)))
        let quarantined = try String(contentsOf: corruptURL, encoding: .utf8)
        #expect(quarantined == brokenJSON)
    }

    @Test func collisionFreeMarkdownExportNamingAndAtomicDiskWrite() throws {
        let scratch = Scratch("voice-note-export")
        let fixedDate = Date(timeIntervalSince1970: 1_765_000_000)

        let model = VoiceNoteModel()
        model.enterListening()
        model.commitFinalSegment("Prepare Q4 architecture review")
        model.stopListening()
        _ = model.saveCurrentNote(now: fixedDate)
        model.enterListening()
        model.applyPartialHypothesis("Follow up on latency budget")

        let markdown = try #require(model.formatMarkdownExport(now: fixedDate))
        #expect(markdown.contains("# Flash Voice Notes"))
        #expect(markdown.contains("## Current Draft"))
        #expect(markdown.contains("Follow up on latency budget"))
        #expect(markdown.contains("## Saved Notes (1)"))
        #expect(markdown.contains("Prepare Q4 architecture review"))

        let firstURL = VoiceNoteModel.uniqueExportURL(in: scratch.url, now: fixedDate)
        #expect(firstURL.lastPathComponent.hasPrefix(VoiceNoteMetrics.exportFilePrefix))
        #expect(firstURL.pathExtension == VoiceNoteMetrics.exportFileExtension)
        #expect(VoiceNoteModel.writeMarkdown(markdown, to: firstURL))

        // Second export at identical timestamp must not overwrite `firstURL`; produces `-2.md`.
        let secondURL = VoiceNoteModel.uniqueExportURL(in: scratch.url, now: fixedDate)
        #expect(secondURL != firstURL)
        #expect(secondURL.lastPathComponent.hasSuffix("-2.md"))

        let readBack = try String(contentsOf: firstURL, encoding: .utf8)
        #expect(readBack == markdown)
    }

    @Test func zeroSpeechTextNoteDeviceNameOrPathLoggingNegativeTest() throws {
        let secretSpeech = "ConfidentialAcquisitionTermSheet42M"
        let secretDevice = "StudioCondenserMicrophoneX9000"
        let secretPath = "/Users/alice/PrivateBoardroom/SecretVoiceExport.md"

        let driver = RecordingVoiceNoteDriver()
        driver.simulatedMicrophoneName = secretDevice
        driver.simulatedExportURL = URL(fileURLWithPath: secretPath)

        let log = RecordingLogSink()
        let controller = VoiceNoteController(driver: driver, log: log)

        controller.show()
        controller.startListening()
        driver.simulatePartial(secretSpeech)
        driver.simulateFinal(secretSpeech)
        controller.stopListening()
        controller.copyTranscript()
        _ = controller.saveCurrentNote()
        _ = controller.exportMarkdown()
        controller.stopAndHide()

        // Numeric/enum telemetry is present.
        #expect(
            log.lines.contains {
                $0.contains("voice_note")
                    && $0.contains("state=listening")
                    && $0.contains("chars=\(secretSpeech.count)")
                    && $0.contains("action=final")
            }
        )
        #expect(
            log.lines.contains {
                $0.contains("voice_note")
                    && $0.contains("notes=1")
                    && $0.contains("action=save_note")
            }
        )
        #expect(
            log.lines.contains {
                $0.contains("voice_note")
                    && $0.contains("action=export_md")
            }
        )

        // Negative privacy proof: NEVER log spoken text, note content, microphone name, or file paths.
        let forbiddenTokens = [
            secretSpeech,
            "ConfidentialAcquisition",
            secretDevice,
            "StudioCondenser",
            "PrivateBoardroom",
            "SecretVoiceExport",
            "/Users/alice",
            secretPath,
        ]
        let combinedLogs = log.lines.joined(separator: "\n")
        for token in forbiddenTokens {
            #expect(!combinedLogs.contains(token))
            #expect(!controller.summaryText.contains(token))
            if let status = controller.model.statusMessage {
                #expect(!status.contains(token))
            }
        }
    }

    @Test func liveOverlayZeroPanelZeroMicEscStopShutdownAndAppDelegateWiring() throws {
        let visible = NSRect(x: 0, y: 0, width: 1440, height: 900)
        let liveDriver = LiveVoiceNoteDriver(
            screenFrameProvider: { visible },
            ordersOnScreen: false,
            usesSystemSpeech: false
        )
        let controller = VoiceNoteController(driver: liveDriver)
        defer { controller.shutdown() }

        // Hidden: zero panel allocated and zero microphone sessions active.
        #expect(liveDriver.hudPanel == nil)
        #expect(!liveDriver.isShown)
        #expect(!liveDriver.isListeningActive)

        controller.show()
        controller.startListening()

        let hud = try #require(liveDriver.hudPanel)
        #expect(liveDriver.isShown)
        #expect(liveDriver.isListeningActive)
        #expect(hud.renderedBadgeText == "LISTENING")
        #expect(hud.isFloatingPanel)
        #expect(hud.canBecomeKey)
        #expect(!hud.canBecomeMain)

        // Esc immediately stops microphone capture and destroys panel.
        hud.cancelOperation(nil)
        #expect(!liveDriver.isListeningActive)
        #expect(liveDriver.hudPanel == nil)
        #expect(!liveDriver.isShown)
        #expect(controller.model.state == .idle)

        // Re-opening + listening + shutdown guarantees complete teardown.
        controller.show()
        controller.startListening()
        #expect(liveDriver.isListeningActive)
        controller.shutdown()
        #expect(!liveDriver.isListeningActive)
        #expect(liveDriver.hudPanel == nil)
        #expect(!liveDriver.isShown)

        // AppDelegate wiring + menu actions + shutdown cleanup.
        let scratch = Scratch("voice-note-delegate")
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

        let voice = try #require(delegate.voiceNote)
        #expect(!voice.isShown)
        #expect(!voice.isListeningActive)
        #expect(!delegate.model.isVoiceNoteVisible)
        #expect(!delegate.model.isVoiceNoteListening)

        delegate.runFlashCommand("voice_note")
        #expect(voice.isShown)
        #expect(!voice.isListeningActive)
        #expect(delegate.model.isVoiceNoteVisible)

        delegate.menuActions.toggleVoiceNoteHud()
        #expect(!voice.isShown)
        #expect(!delegate.model.isVoiceNoteVisible)

        delegate.runFlashCommand("voice_note_toggle")
        #expect(voice.isShown)
        #expect(voice.isListeningActive)
        #expect(delegate.model.isVoiceNoteListening)

        delegate.menuActions.toggleVoiceNoteDictation()
        #expect(!voice.isListeningActive)
        #expect(!delegate.model.isVoiceNoteListening)

        delegate.shutdown()
        #expect(delegate.voiceNote == nil)
        #expect(!delegate.model.isVoiceNoteVisible)
        #expect(!delegate.model.isVoiceNoteListening)
    }

    @Test func offMainSpeechAndMicAuthorizationCallbacksNeverTrapMainActor() async {
        let speechStatus: SFSpeechRecognizerAuthorizationStatus = await withCheckedContinuation { cont in
            LiveVoiceNoteDriver.requestSpeechAuthorization(
                using: { handler in
                    DispatchQueue.global(qos: .userInitiated).async {
                        handler(.authorized)
                    }
                },
                completion: { status in
                    cont.resume(returning: status)
                }
            )
        }
        #expect(speechStatus == .authorized)

        let micGranted: Bool = await withCheckedContinuation { cont in
            LiveVoiceNoteDriver.requestMicrophoneAccess(
                using: { handler in
                    DispatchQueue.global(qos: .userInitiated).async {
                        handler(true)
                    }
                },
                completion: { granted in
                    cont.resume(returning: granted)
                }
            )
        }
        #expect(micGranted)
    }

    @Test func recognizerErrorAndOffMainAudioRouteChangePreserveDictatedTranscript() async {
        let driver = RecordingVoiceNoteDriver()
        let controller = VoiceNoteController(driver: driver)
        controller.show()
        controller.startListening()
        driver.simulateFinal("First sentence.")
        driver.simulatePartial("Unfinished thought in progress")

        // Recognizer error must preserve the active session's partial transcript in committedText.
        driver.simulateError("On-device dictation session ended")
        #expect(controller.model.state == .error)
        #expect(controller.model.liveTranscript == "First sentence. Unfinished thought in progress")
        #expect(controller.model.committedText == "First sentence. Unfinished thought in progress")

        // Audio route change observer delivered off-main hops cleanly without isolation traps.
        final class OnceResume: @unchecked Sendable {
            private let lock = NSLock()
            private var resumed = false
            func tryClaim() -> Bool {
                lock.lock()
                defer { lock.unlock() }
                guard !resumed else { return false }
                resumed = true
                return true
            }
        }
        let once = OnceResume()
        var token: (any NSObjectProtocol)?
        defer {
            if let token {
                NotificationCenter.default.removeObserver(token)
            }
        }
        let observed: Bool = await withCheckedContinuation { cont in
            token = LiveVoiceNoteDriver.observeAudioConfigurationChange(
                for: nil,
                center: NotificationCenter.default
            ) {
                if once.tryClaim() {
                    cont.resume(returning: true)
                }
            }
            DispatchQueue.global(qos: .userInitiated).async {
                NotificationCenter.default.post(name: .AVAudioEngineConfigurationChange, object: nil)
            }
        }
        #expect(observed)
    }

    @Test func transientStoreLoadFailureDoesNotOverwriteSavedNotesOnDisk() throws {
        let scratch = Scratch("voice-note-load-guard")
        let fileURL = scratch.url.appending(path: "voice-notes.json")
        let existing = [
            VoiceNoteItem(text: "Keep note one", createdAt: Date(timeIntervalSince1970: 1_765_000_000)),
            VoiceNoteItem(text: "Keep note two", createdAt: Date(timeIntervalSince1970: 1_765_000_060)),
        ]
        let writer = FileVoiceNoteStore(fileURL: fileURL)
        writer.save(existing)

        // Simulate a transient read failure on an existing notes file.
        struct TransientIOError: Error {}
        var failReads = true
        let guardedStore = FileVoiceNoteStore(fileURL: fileURL) { url in
            if failReads { throw TransientIOError() }
            return try Data(contentsOf: url)
        }
        #expect(guardedStore.load().isEmpty)
        #expect(guardedStore.lastLoadFailed)

        // Saving while the file is still unreadable must NOT clobber the existing file on disk.
        let added = VoiceNoteItem(text: "New note three", createdAt: Date(timeIntervalSince1970: 1_765_000_120))
        guardedStore.save([added])
        #expect(FileVoiceNoteStore(fileURL: fileURL).load().count == 2)

        // Once readable again, saving merges recovered notes with the new note instead of wiping them.
        failReads = false
        guardedStore.save([added])
        let reloaded = FileVoiceNoteStore(fileURL: fileURL).load()
        #expect(reloaded.count == 3)
        #expect(reloaded.map(\.text).contains("Keep note one"))
        #expect(reloaded.map(\.text).contains("Keep note two"))
        #expect(reloaded.map(\.text).contains("New note three"))
    }
}
