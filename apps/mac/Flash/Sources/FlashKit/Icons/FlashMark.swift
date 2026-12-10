import AppKit

/// The Flash mark for the footer: the glyph of `design/icon`, copied into the bundle by
/// `just mac-app`. Its shapes are black on clear, so it is a template image and takes the tint it
/// is drawn with. NSImage reads SVG on this macOS (`NSImage.imageTypes` lists `public.svg-image`).
public enum FlashMark {
    /// The bundle's resource name.
    public static let resource = "FlashMark"

    /// The mark from `bundle`; nil outside an app bundle (the logic tests pass their own).
    @MainActor
    public static func image(in bundle: Bundle) -> NSImage? {
        guard let url = bundle.url(forResource: resource, withExtension: "svg"),
            let image = NSImage(contentsOf: url)
        else { return nil }
        image.isTemplate = true
        return image
    }

    /// The mark from the app's own bundle.
    @MainActor
    public static func image() -> NSImage? {
        image(in: .main)
    }

    /// The template mark sized cleanly for the macOS menu bar status item (`16 x 16`).
    /// When `nightly` is true, composites a small warm amber badge dot on the bottom-right corner
    /// so Nightly stands apart from Stable in the menu bar.
    @MainActor
    public static func menuBarImage(
        in bundle: Bundle = .main,
        nightly: Bool = AppReleaseChannel.current.isNightly
    ) -> NSImage? {
        guard let img = image(in: bundle)?.copy() as? NSImage else { return nil }
        let side = PanelChromeMetrics.menuBarGlyphSize
        img.size = NSSize(width: side, height: side)
        guard nightly else {
            img.isTemplate = true
            return img
        }
        let badged = NSImage(size: NSSize(width: side, height: side), flipped: false) { rect in
            FlashColor.textPrimary.set()
            img.draw(in: rect)
            let dot = PanelChromeMetrics.menuBarBadgeDotSize
            let inset = PanelChromeMetrics.menuBarBadgeInset
            let dotRect = NSRect(x: rect.maxX - dot - inset, y: inset, width: dot, height: dot)
            FlashColor.nightlyMenuBarDot.setFill()
            NSBezierPath(ovalIn: dotRect).fill()
            return true
        }
        badged.isTemplate = false
        return badged
    }
}

/// Loads the high-resolution Flash squircle app icon (`AppIcon.icns`, 512pt / 1024px) directly
/// from the app bundle, avoiding both IconServices cache staleness and macOS 26/27 returning a
/// 32pt logical size from `NSApplication.shared.applicationIconImage`.
public enum AppBrandIcon {
    @MainActor
    public static func image(in bundle: Bundle = .main) -> NSImage? {
        if let url = bundle.url(forResource: "AppIcon", withExtension: "icns"),
            let icns = NSImage(contentsOf: url)
        {
            return icns
        }
        if bundle.bundleURL.pathExtension == "app",
            let appIcon = NSApplication.shared.applicationIconImage
        {
            return appIcon
        }
        return SearchMark.image(in: bundle)
    }
}
