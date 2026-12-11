import Testing

@testable import FlashKit

/// The quiet group name after a built-in command's title.
@MainActor
struct CommandGroupLabelTests {
    @Test func aCommandNamesItsFeatureByItsStableIDPrefix() {
        #expect(CommandGroupLabel.label(forStableID: "clipboard.history") == "Clipboard")
        #expect(CommandGroupLabel.label(forStableID: "files.search") == "Files")
        #expect(CommandGroupLabel.label(forStableID: "system.lock") == "System")
        #expect(CommandGroupLabel.label(forStableID: "app_notes.search") == "Notes")
    }

    @Test func flashsOwnCommandsAndUnknownIDsCarryNoLabel() {
        #expect(CommandGroupLabel.label(forStableID: "flash.settings") == nil)
        #expect(CommandGroupLabel.label(forStableID: "flash.whats_new") == nil)
        #expect(CommandGroupLabel.label(forStableID: "nodot") == nil)
        #expect(CommandGroupLabel.label(forStableID: "") == nil)
        #expect(CommandGroupLabel.label(forStableID: "unknown.thing") == nil)
    }

    @Test func aLabelNeverRepeatsTheTitle() {
        #expect(CommandGroupLabel.label(forStableID: "store.open", title: "Store") == nil)
        #expect(CommandGroupLabel.label(forStableID: "store.publish", title: "Publish to Store") == "Store")
    }

    @Test func noLabelNamesAnotherLauncher() {
        for label in CommandGroupLabel.labels.values {
            #expect(!label.localizedCaseInsensitiveContains("raycast"))
        }
    }
}
