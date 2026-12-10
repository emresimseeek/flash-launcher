import AppKit
import WebKit

/// Sandboxed zero-JavaScript vector SVG & raster image preview card (`RowVisual::Image`)
/// with a subtle transparency checkerboard background and crisp Retina vector rendering.
@MainActor
public final class PluginImagePreviewView: NSView {
    private let webView: WKWebView
    private let captionLabel = NSTextField(labelWithString: "")
    private var lastMarkup = ""

    public override init(frame frameRect: NSRect) {
        let config = WKWebViewConfiguration()
        config.defaultWebpagePreferences.allowsContentJavaScript = false
        config.websiteDataStore = .nonPersistent()
        self.webView = WKWebView(frame: .zero, configuration: config)
        super.init(frame: frameRect)
        setupViews()
    }

    @available(*, unavailable)
    public required init?(coder: NSCoder) {
        fatalError("init(coder:) is not supported")
    }

    private func setupViews() {
        wantsLayer = true
        layer?.cornerRadius = SurfaceCraftMetrics.svgPreviewRadius
        layer?.masksToBounds = true
        setAccessibilityIdentifier("flash.visual.imagePreview")

        webView.translatesAutoresizingMaskIntoConstraints = false
        addSubview(webView)

        captionLabel.font = SurfaceCraftMetrics.translatorMetaFont
        captionLabel.textColor = FlashColor.textSecondary
        captionLabel.alignment = .center
        captionLabel.lineBreakMode = .byTruncatingTail
        captionLabel.translatesAutoresizingMaskIntoConstraints = false
        addSubview(captionLabel)

        NSLayoutConstraint.activate([
            webView.leadingAnchor.constraint(equalTo: leadingAnchor),
            webView.trailingAnchor.constraint(equalTo: trailingAnchor),
            webView.topAnchor.constraint(equalTo: topAnchor),
            webView.bottomAnchor.constraint(equalTo: bottomAnchor),

            captionLabel.leadingAnchor.constraint(
                equalTo: leadingAnchor, constant: SurfaceCraftMetrics.gridSwatchPad),
            captionLabel.trailingAnchor.constraint(
                equalTo: trailingAnchor, constant: -SurfaceCraftMetrics.gridSwatchPad),
            captionLabel.bottomAnchor.constraint(
                equalTo: bottomAnchor, constant: -SurfaceCraftMetrics.gridGlyphPad),
        ])
    }

    public override var intrinsicContentSize: NSSize {
        NSSize(width: NSView.noIntrinsicMetric, height: SurfaceCraftMetrics.svgPreviewHeight)
    }

    public func configure(_ model: PluginVisualsState.ImagePreview) {
        captionLabel.stringValue = model.caption
        captionLabel.isHidden = model.caption.isEmpty
        setAccessibilityElement(true)
        setAccessibilityLabel(model.caption.isEmpty ? "SVG Preview" : model.caption)

        let dark = effectiveAppearance.bestMatch(from: [.darkAqua, .aqua]) == .darkAqua
        let markup = Self.buildPreviewHTML(svgOrRef: model.src, checkerboard: model.checkerboard, dark: dark)
        if markup != lastMarkup {
            lastMarkup = markup
            webView.loadHTMLString(markup, baseURL: nil)
        }
    }

    private static func buildPreviewHTML(svgOrRef: String, checkerboard: Bool, dark: Bool) -> String {
        let palette = SurfaceCraftMetrics.svgPreviewCss(checkerboard: checkerboard, dark: dark)
        let bodyContent = svgOrRef.trimmingCharacters(in: .whitespacesAndNewlines).hasPrefix("<svg") ? svgOrRef : ""
        return """
            <!doctype html>
            <html>
            <head>
            <meta charset="utf-8">
            <meta http-equiv="Content-Security-Policy" content="default-src 'none'; style-src 'unsafe-inline'; img-src data:;">
            <style>
            html,body{margin:0;padding:0;width:100%;height:100%;overflow:hidden;display:flex;align-items:center;justify-content:center;color:\(palette.fg);\(palette.bgCss)}
            svg{max-width:70%;max-height:72%;width:auto;height:auto;display:block;}
            </style>
            </head>
            <body>\(bodyContent)</body>
            </html>
            """
    }
}
