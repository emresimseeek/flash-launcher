import AppKit

/// Hosts the active web view edge-to-edge in the launcher's list area with a thin Stitch Midnight
/// Sapphire loading progress bar along the top divider.
@MainActor
final class WebPanelContainerView: NSView {
    private let progressTrack = NSView()
    private let progressBar = NSView()
    private var progressFraction: Double = 0
    private weak var hostedView: NSView?
    var progressWidth: CGFloat { progressBar.frame.width }
    override var isFlipped: Bool { true }

    override init(frame frameRect: NSRect) {
        super.init(frame: frameRect)
        wantsLayer = true

        progressTrack.wantsLayer = true
        progressTrack.isHidden = true
        addSubview(progressTrack)

        progressBar.wantsLayer = true
        progressBar.isHidden = true
        addSubview(progressBar)
        refreshColors()
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { nil }

    func attach(_ view: NSView?) {
        if hostedView === view { return }
        hostedView?.removeFromSuperview()
        hostedView = view
        guard let view else { return }
        view.translatesAutoresizingMaskIntoConstraints = true
        view.autoresizingMask = [.width, .height]
        view.frame = bounds
        addSubview(view, positioned: .below, relativeTo: progressTrack)
    }

    func updateProgress(isLoading: Bool, fraction: Double) {
        progressTrack.isHidden = !isLoading
        progressBar.isHidden = !isLoading
        progressFraction = max(.zero, min(1, fraction))
        layoutProgressBar()
    }

    override func viewDidChangeEffectiveAppearance() {
        super.viewDidChangeEffectiveAppearance()
        refreshColors()
    }

    private func refreshColors() {
        progressTrack.layer?.backgroundColor = FlashColor.stitchProgressTrackCGColor(for: self)
        progressBar.layer?.backgroundColor = FlashColor.stitchSapphireProgressCGColor(for: self)
    }

    override func layout() {
        super.layout()
        refreshColors()
        hostedView?.frame = bounds
        layoutProgressBar()
    }

    private func layoutProgressBar() {
        let barH = StitchPagesMetrics.webProgressHeight
        progressTrack.frame = NSRect(x: .zero, y: .zero, width: bounds.width, height: barH)
        progressBar.frame = NSRect(
            x: .zero,
            y: .zero,
            width: bounds.width * CGFloat(progressFraction),
            height: barH
        )
    }
}
