import AppKit
import FlashKit

@main
@MainActor
enum FlashApp {
    // Retained for the process lifetime because `NSApplication.delegate` is weak.
    private static var delegate: AppDelegate?

    static func main() {
        let app = NSApplication.shared
        let appDelegate = AppDelegate()
        delegate = appDelegate
        app.delegate = appDelegate
        app.run()
    }
}
