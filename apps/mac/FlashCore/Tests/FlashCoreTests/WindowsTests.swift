import Foundation
import Testing

@testable import FlashCore

@Suite(.serialized) @MainActor struct WindowsTests {
    @Test func windowPlaceCommandsAndLayoutsRoundTrip() throws {
        let dir = testDataDirectory("swift-windows")
        let core = try Core(dataDirectory: dir, features: [.windows, .windowLayouts]) { _ in }
        let screen = WindowScreen(
            frame: WindowRect(x: 0, y: 0, width: 1440, height: 900),
            visible: WindowRect(x: 0, y: 25, width: 1440, height: 875),
            scale: 1.0
        )
        let commands = try core.windowCommands()
        #expect(commands.count == 18)
        #expect(commands.first?.itemKey == "windows:left_half")

        let placed = try core.windowPlace(
            WindowRequest(
                screens: [screen],
                window: WindowRect(x: 100, y: 100, width: 400, height: 300),
                windowToken: 1,
                command: "left_half"
            )
        )
        #expect(placed.frame == WindowRect(x: 0, y: 25, width: 720, height: 875))

        let customID = try core.addWindowCommand(
            WindowCommandSpec(
                name: "Left 60",
                anchor: .left,
                width: WindowLength(value: 60, unit: .percent),
                height: WindowLength(value: 100, unit: .percent)
            )
        )
        #expect(try core.windowCommands().count == 19)
        try core.removeWindowCommand(customID)
        #expect(try core.windowCommands().count == 18)

        let saved = try core.saveWindowLayout(
            WindowLayoutDraft(
                name: "Coding",
                screens: [screen],
                windows: [WindowLayoutDraftWindow(app: "com.apple.Terminal", frame: placed.frame)]
            )
        )
        #expect(saved.dropped == 0)
        let layouts1 = try core.windowLayouts()
        #expect(layouts1.map(\.name) == ["Coding"])
        try core.renameWindowLayout(saved.id, "Dev")
        let layouts2 = try core.windowLayouts()
        #expect(layouts2.map(\.name) == ["Dev"])
        try core.removeWindowLayout(saved.id)
        #expect(try core.windowLayouts().isEmpty)
    }
}
