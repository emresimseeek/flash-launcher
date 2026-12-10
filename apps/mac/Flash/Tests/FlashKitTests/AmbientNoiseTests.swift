import AppKit
import Foundation
import Testing

@testable import FlashKit

@Suite("Offline Synthesized Ambient Focus Noise Mixer")
@MainActor
struct AmbientNoiseTests {
    @Test func allFourDspSynthesizersProduceFiniteBoundedNonSilentOutput() {
        let sampleCount = 4_096

        for layer in AmbientLayer.allCases {
            var dsp = AmbientDspEngine(seed: AmbientNoiseMetrics.defaultSeed)
            var sumSquares: Double = 0
            for _ in 0..<sampleCount {
                let sample = dsp.nextSample(for: layer)
                #expect(sample.isFinite)
                #expect(sample >= -1.0 && sample <= 1.0)
                sumSquares += Double(sample) * Double(sample)
            }
            let rms = sqrt(sumSquares / Double(sampleCount))
            #expect(rms > 0.01, "Expected audible RMS for \(layer.rawValue), got \(rms)")
        }

        // Full 4-layer overdrive mix at 100% stays strictly bounded inside [-1.0, 1.0].
        var mixEngine = AmbientDspEngine(seed: AmbientNoiseMetrics.secondarySeed)
        var mixSquares: Double = 0
        for _ in 0..<sampleCount {
            let mixed = mixEngine.nextMixedSample(master: 1.0, brown: 1.0, pink: 1.0, rain: 1.0, white: 1.0)
            #expect(mixed.isFinite)
            #expect(mixed >= -1.0 && mixed <= 1.0)
            mixSquares += Double(mixed) * Double(mixed)
        }
        #expect(sqrt(mixSquares / Double(sampleCount)) > 0.05)

        // Zero master produces exact silence; softClip sanitizes NaN and Inf.
        #expect(mixEngine.nextMixedSample(master: 0.0, brown: 1.0, pink: 1.0, rain: 1.0, white: 1.0) == 0.0)
        #expect(AmbientDspEngine.softClip(Float.nan) == 0.0)
        #expect(AmbientDspEngine.softClip(Float.infinity) == 0.0)
        #expect(AmbientDspEngine.softClip(-Float.infinity) == 0.0)

        // Lock-free atomic gain bridge round-trips normalized [0...1] gains cleanly.
        let bridge = AmbientDspGainBridge(levels: AmbientPreset.rainyStudy.layerLevels(master: 50))
        let gains = bridge.readGains()
        #expect(abs(gains.master - 0.50) < 0.001)
        #expect(abs(gains.rain - 0.85) < 0.001)
        #expect(abs(gains.brown - 0.30) < 0.001)
    }

    @Test func presetsVolumeClampingAndSummaryFormatting() {
        #expect(AmbientNoiseModel.clampVolume(-20) == 0)
        #expect(AmbientNoiseModel.clampVolume(45) == 45)
        #expect(AmbientNoiseModel.clampVolume(250) == 100)

        let model = AmbientNoiseModel()
        #expect(!model.isPlaying)
        #expect(model.activePreset == .deepFocus)
        #expect(model.levels.master == 45)
        #expect(model.summaryText == "Ambient \u{00B7} Off")

        #expect(model.togglePlayPause(nowMs: 1_000))
        #expect(model.summaryText == "Ambient \u{00B7} Deep Focus \u{00B7} 45%")

        model.applyPreset(.rainyStudy)
        #expect(model.activePreset == .rainyStudy)
        #expect(model.levels.rain == AmbientNoiseMetrics.rainyStudyRain)
        #expect(model.levels.master == 45)
        #expect(model.summaryText == "Ambient \u{00B7} Rainy Study \u{00B7} 45%")

        model.applyPreset(.cabinRumble)
        #expect(model.activePreset == .cabinRumble)
        #expect(model.levels.brown == AmbientNoiseMetrics.cabinRumbleBrown)

        // Customizing a single layer switches activePreset to nil ("Custom").
        model.setLayerVolume(.white, volume: 150)
        #expect(model.levels.white == 100)
        #expect(model.activePreset == nil)
        model.setMasterVolume(60)
        #expect(model.summaryText == "Ambient \u{00B7} Custom \u{00B7} 60%")
    }

    @Test func sleepTimerCountsDownMonotonicallyAndAutoStopsOnce() {
        let model = AmbientNoiseModel()
        model.setPlaying(true, nowMs: 10_000)
        model.setSleepTimer(.minutes15, nowMs: 10_000)
        #expect(model.sleepRemainingMs == 900_000)
        #expect(AmbientNoiseModel.formatSleepRemaining(ms: 900_000) == "15:00")

        // Backward clock is ignored monotonically.
        let back = model.tick(nowMs: 5_000, isShown: true)
        #expect(back.sleepRemainingMs == 900_000)
        #expect(!back.justAutoStopped)

        // Advance 5 minutes -> 10:00 remaining.
        let mid = model.tick(nowMs: 310_000, isShown: true)
        #expect(mid.isPlaying)
        #expect(mid.sleepRemainingFormatted == "10:00")
        #expect(!mid.justAutoStopped)

        // Advance past 15 minutes -> auto-stops with one-shot justAutoStopped.
        let done = model.tick(nowMs: 920_000, isShown: true)
        #expect(!done.isPlaying)
        #expect(done.justAutoStopped)
        #expect(done.sleepRemainingMs == 0)

        // Subsequent tick does not re-fire justAutoStopped.
        let after = model.tick(nowMs: 930_000, isShown: true)
        #expect(!after.justAutoStopped)
    }

    @Test func controllerAndLivePanelVerifyZeroEngineWhileOffAndCleanTeardown() throws {
        let visible = NSRect(x: 0, y: 0, width: 1440, height: 900)
        let liveDriver = LiveAmbientNoiseDriver(
            screenFrameProvider: { visible },
            ordersOnScreen: false,
            startsAudioEngine: false,
            startsTimer: false
        )
        defer { liveDriver.tearDown() }

        // Zero engine, zero panel, zero timer while off.
        #expect(liveDriver.engine == nil)
        #expect(liveDriver.panel == nil)
        #expect(!liveDriver.isAudioRunning)
        #expect(!liveDriver.hasSleepTimer)

        let model = AmbientNoiseModel()
        liveDriver.showOrUpdate(snapshot: model.snapshot(isShown: true))
        let panel = try #require(liveDriver.panel)
        #expect(liveDriver.isShown)
        #expect(liveDriver.engine == nil)
        #expect(panel.isMovable)
        #expect(panel.isMovableByWindowBackground)
        #expect(!panel.ignoresMouseEvents)
        #expect(!panel.canBecomeKey)
        #expect(!panel.canBecomeMain)
        #expect(panel.isFloatingPanel)
        #expect(panel.level == .floating)
        #expect(panel.collectionBehavior.contains(.canJoinAllSpaces))
        #expect(panel.collectionBehavior.contains(.fullScreenAuxiliary))
        #expect(panel.collectionBehavior.contains(.ignoresCycle))

        let docked = AmbientNoiseModel.topRightFrame(in: visible)
        #expect(docked.origin.x == visible.maxX - AmbientNoiseMetrics.panelWidth - AmbientNoiseMetrics.screenMargin)
        #expect(docked.origin.y == visible.maxY - AmbientNoiseMetrics.panelHeight - AmbientNoiseMetrics.screenMargin)

        liveDriver.tearDown()
        #expect(liveDriver.panel == nil)
        #expect(liveDriver.engine == nil)

        // Controller flow with headless RecordingAmbientNoiseDriver.
        let rec = RecordingAmbientNoiseDriver()
        let log = RecordingLogSink()
        var clockMs: Int64 = 1_000
        let controller = AmbientNoiseController(driver: rec, nowMs: { clockMs }, log: log)

        #expect(controller.togglePanel())
        #expect(controller.isShown)
        #expect(!rec.isAudioRunning)

        #expect(controller.togglePlayPause())
        #expect(rec.isAudioRunning)
        controller.selectSleepTimer(.minutes15)
        #expect(rec.hasSleepTimer)

        clockMs += 900_000
        _ = controller.tickSleepTimer()
        #expect(!controller.isPlaying)
        #expect(!rec.isAudioRunning)
        #expect(!rec.hasSleepTimer)
        #expect(log.lines.contains { $0.contains("ambient_noise") && $0.contains("preset=deep_focus") })
    }

    @Test func audioStartGateBacksOffRefusesWhileWaitingAndGivesUpUntilStopped() {
        var gate = AmbientAudioRetry()
        #expect(gate.canStart)

        // A pending retry closes the gate, so panel updates and sleep ticks never rebuild an engine meanwhile.
        let first = gate.recordFailure()
        #expect(first == .retry(afterMs: 500))
        #expect(!gate.canStart)
        gate.retryDue()
        #expect(gate.canStart)

        let second = gate.recordFailure()
        #expect(second == .retry(afterMs: 1_000))
        gate.retryDue()
        let third = gate.recordFailure()
        #expect(third == .retry(afterMs: 2_000))
        gate.retryDue()

        let fourth = gate.recordFailure()
        #expect(fourth == .giveUp(attempts: AmbientAudioRetry.maxAttempts))
        #expect(gate.hasGivenUp)
        #expect(!gate.canStart)
        gate.retryDue()
        #expect(!gate.canStart)

        // Only a stop opens the gate again, with the full set of attempts.
        gate.reset()
        #expect(gate.canStart)
        #expect(gate.failures == 0)

        // A start that works also restores the full schedule for the next device change.
        let afterReset = gate.recordFailure()
        #expect(afterReset == .retry(afterMs: 500))
        gate.retryDue()
        gate.recordSuccess()
        #expect(gate.failures == 0)
        let afterSuccess = gate.recordFailure()
        #expect(afterSuccess == .retry(afterMs: 500))
    }

    @Test func configurationChangeRebuildsOnlyTheCurrentStoppedEngine() {
        // The device change stopped the engine the driver holds now: rebuild it.
        #expect(
            AmbientAudioRetry.rebuildsAfterConfigurationChange(
                isCurrentGeneration: true,
                hasEngine: true,
                isEngineRunning: false
            )
        )
        // Posted while start() was bringing the engine up, which came up running anyway: rebuilding could loop.
        #expect(
            !AmbientAudioRetry.rebuildsAfterConfigurationChange(
                isCurrentGeneration: true,
                hasEngine: true,
                isEngineRunning: true
            )
        )
        // A change for an engine already replaced, or after a stop or a failed start, changes nothing.
        #expect(
            !AmbientAudioRetry.rebuildsAfterConfigurationChange(
                isCurrentGeneration: false,
                hasEngine: true,
                isEngineRunning: false
            )
        )
        #expect(
            !AmbientAudioRetry.rebuildsAfterConfigurationChange(
                isCurrentGeneration: true,
                hasEngine: false,
                isEngineRunning: false
            )
        )
    }

    @Test func controllerStopsPlaybackOnceWhenAudioOutputCannotRestart() {
        let rec = RecordingAmbientNoiseDriver()
        let log = RecordingLogSink()
        var clockMs: Int64 = 1_000
        let controller = AmbientNoiseController(driver: rec, nowMs: { clockMs }, log: log)
        var statuses: [String] = []
        var lastSnapshot: AmbientNoiseSnapshot?

        #expect(controller.togglePanel())
        #expect(controller.togglePlayPause())
        #expect(rec.isAudioRunning)
        controller.onStatus = { statuses.append($0) }
        controller.onStateChange = { lastSnapshot = $0 }

        clockMs += 2_000
        rec.simulateAudioFailure(AmbientAudioFailure(attempts: 4, errorCode: -10_851))
        #expect(!controller.isPlaying)
        #expect(!rec.isAudioRunning)
        #expect(rec.stopCount == 1)
        #expect(lastSnapshot?.isPlaying == false)
        #expect(rec.lastSnapshot?.isPlaying == false)
        #expect(statuses == ["Ambient audio unavailable"])
        #expect(log.lines.contains("ambient_noise audio_failed=1 attempts=4 code=-10851"))

        // A late second report while already stopped changes nothing and says nothing.
        rec.simulateAudioFailure(AmbientAudioFailure(attempts: 4, errorCode: -10_851))
        #expect(rec.stopCount == 1)
        #expect(statuses.count == 1)

        controller.shutdown()
        let isFailureCallbackCleared = rec.onAudioFailure == nil
        #expect(isFailureCallbackCleared)
    }

    @Test func appDelegateWiresAmbientNoiseCommandsMenuAndShutdownCleanup() throws {
        let scratch = Scratch("ambient-noise-delegate")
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

        let mixer = try #require(delegate.ambientNoise)
        #expect(!mixer.isShown)
        #expect(!mixer.isPlaying)
        #expect(!delegate.model.isAmbientNoiseVisible)
        #expect(!delegate.model.isAmbientNoisePlaying)

        // Open mini mixer and toggle playback through Flash commands.
        delegate.runFlashCommand("ambient_noise")
        #expect(mixer.isShown)
        #expect(delegate.model.isAmbientNoiseVisible)

        delegate.runFlashCommand("ambient_toggle")
        #expect(mixer.isPlaying)
        #expect(delegate.model.isAmbientNoisePlaying)

        // Preset menu action switches preset cleanly.
        delegate.menuActions.selectAmbientNoisePreset(.rainyStudy)
        #expect(mixer.model.activePreset == .rainyStudy)
        #expect(mixer.isPlaying)

        // Shutdown stops audio, hides panel, and clears references cleanly.
        delegate.shutdown()
        #expect(delegate.ambientNoise == nil)
        #expect(!delegate.model.isAmbientNoiseVisible)
        #expect(!delegate.model.isAmbientNoisePlaying)
        #expect(!mixer.isPlaying)
    }
}
