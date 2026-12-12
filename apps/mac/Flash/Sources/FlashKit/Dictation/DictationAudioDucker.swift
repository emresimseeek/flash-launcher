import Foundation

/// Lowers or mutes the Mac's sound while the microphone listens and puts back exactly what was
/// there before. `restore()` is idempotent, so stop, cancel, an error and quit may all call it.
@MainActor
public final class DictationAudioDucker {
    private let volume: AudioVolumeController
    /// What was changed, so only that is put back.
    private enum Change {
        case ducked(previous: Float32, wasMuted: Bool)
        case muted
    }

    private var change: Change?

    public init(volume: AudioVolumeController) {
        self.volume = volume
    }

    public var isHolding: Bool { change != nil }

    public func begin(_ mode: DictationDuckMode) {
        guard change == nil else { return }
        switch mode {
        case .off:
            return
        case .duck:
            // Already silent or already quiet: there is nothing to lower, so nothing to restore.
            guard !volume.isMuted(), let current = volume.currentVolumeScalar() else { return }
            let target = current * DictationMetrics.duckFactor
            guard current > target, volume.setAbsoluteVolume(target).failure == nil else { return }
            change = .ducked(previous: current, wasMuted: false)
        case .mute:
            guard !volume.isMuted(), volume.toggleMute().failure == nil else { return }
            change = .muted
        }
    }

    public func restore() {
        guard let change else { return }
        self.change = nil
        switch change {
        case .ducked(let previous, let wasMuted):
            // `setAbsoluteVolume` clears mute when it raises the level, so mute goes back second.
            volume.setAbsoluteVolume(previous)
            if wasMuted, !volume.isMuted() {
                _ = volume.toggleMute()
            }
        case .muted:
            if volume.isMuted() {
                _ = volume.toggleMute()
            }
        }
    }
}
