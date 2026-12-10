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
    @MainActor
    public static func menuBarImage(in bundle: Bundle = .main) -> NSImage? {
        guard let img = image(in: bundle)?.copy() as? NSImage else { return nil }
        img.size = NSSize(width: PanelChromeMetrics.menuBarGlyphSize, height: PanelChromeMetrics.menuBarGlyphSize)
        img.isTemplate = true
        return img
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
