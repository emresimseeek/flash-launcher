import AppKit

/// The search row's mark: the Flash app icon for the drawing appearance, light (midnight sapphire
/// plate, luminous blades) or dark (obsidian plate, sapphire glow and silver blades). Four PNGs are
/// copied into the bundle by `just mac-app`; the bundle has no asset catalog for images, and
/// `swift test` has no bundle at all, so the PNGs are read by URL.
public enum SearchMark {
    /// The light look's resource name; the dark one ends in `-dark`, and each has an `@2x` twin.
    public static let lightResource = "SearchMark-light"
    public static let darkResource = "SearchMark-dark"

    /// One image that draws the Obsidian Dark Flash mark; nil when `bundle` lacks the dark asset files.
    @MainActor
    public static func image(in bundle: Bundle) -> NSImage? {
        guard let dark = load(darkResource, from: bundle) else {
            return nil
        }
        let image = NSImage(size: dark.size, flipped: false) { rect in
            dark.draw(in: rect)
            return true
        }
        image.cacheMode = .never
        image.accessibilityDescription = "Flash"
        return image
    }

    /// The mark from the app's own bundle.
    @MainActor
    public static func image() -> NSImage? {
        image(in: .main)
    }

    // Both scales in one image, so AppKit picks the 2x bitmap on a Retina display.
    private static func load(_ name: String, from bundle: Bundle) -> NSImage? {
        guard let one = bundle.url(forResource: name, withExtension: "png"),
            let two = bundle.url(forResource: name + "@2x", withExtension: "png"),
            let base = NSImage(contentsOf: one), let retina = NSImageRep(contentsOf: two)
        else { return nil }
        retina.size = base.size
        base.addRepresentation(retina)
        return base
    }
}
