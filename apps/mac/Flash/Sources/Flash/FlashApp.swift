import FlashKit
import SwiftUI

@main
struct FlashApp: App {
    // Declared once, as Apple requires; the delegate owns every part of the app.
    @NSApplicationDelegateAdaptor(AppDelegate.self) private var delegate

    var body: some Scene {
        // With `isInserted`, removing the item only sets the binding to false: Flash keeps running
        // and the hotkey still works.
        MenuBarExtra(isInserted: Bindable(delegate.model).isMenuBarInserted) {
            MenuContent(model: delegate.model, actions: delegate.menuActions)
        } label: {
            if let mark = FlashMark.menuBarImage() {
                Image(nsImage: mark)
                    .accessibilityLabel("Flash")
            } else {
                Image(systemName: "command")
                    .accessibilityLabel("Flash")
            }
        }
        .menuBarExtraStyle(.window)
    }
}
