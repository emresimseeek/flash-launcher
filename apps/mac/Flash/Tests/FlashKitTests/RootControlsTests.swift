import FlashCore
import Foundation
import Testing

@testable import FlashKit

@MainActor
@Suite struct RootControlsTests {
    @Test func disableEntryWritesAndRebuilds() {
        let fixture = ControllerFixture()
        fixture.controller.core = fixture.core
        fixture.core.state.withLock { state in
            state.homeRows = [ResultRow(title: "Safari", iconKey: "com.apple.Safari", kind: ResultRow.appKind)]
            state.homeSections = HomeSections(flashRows: 0, pinned: 1, suggested: 0)
            state.itemKeys = ["apps:com.apple.Safari"]
        }
        fixture.controller.show()
        let homeBefore = fixture.core.state.withLock { $0.homeCalls }
        fixture.controller.performEntry(.disableItem)
        let (disabled, homeAfter) = fixture.core.state.withLock { ($0.disabledCalls, $0.homeCalls) }
        #expect(disabled == ["apps:com.apple.Safari"])
        #expect(homeAfter > homeBefore)
    }

    @Test func resetRankingEntryCallsForget() {
        let fixture = ControllerFixture()
        fixture.controller.core = fixture.core
        fixture.core.state.withLock { state in
            state.itemKeys = ["apps:com.apple.Safari"]
        }
        fixture.controller.show()
        fixture.session.textChanged("s")
        fixture.session.deliver(
            FakeBlock(queryNo: 1, blockNo: 1, rows: [ResultRow(title: "Safari", iconKey: "com.apple.Safari", kind: 0)])
        )
        fixture.controller.performEntry(.resetRanking)
        let forgotten = fixture.core.state.withLock { $0.forgottenKeys }
        #expect(forgotten == ["apps:com.apple.Safari"])
    }

    @Test func searchPageListsSourcesAndDisabled() {
        let core = FakeCore()
        core.state.withLock { state in
            state.rootSources = [
                RootSource(name: "files", title: "Files", isOff: false),
                RootSource(name: "snippets", title: "Snippets", isOff: true),
            ]
            state.disabledItems = [
                DisabledItem(itemKey: "apps:com.apple.Safari", title: "Safari", kind: 0, isMissing: false),
                DisabledItem(itemKey: "apps:com.missing.App", title: "", kind: 0, isMissing: true),
            ]
            state.settings["root.sensitivity"] = "\"high\""
        }
        let model = SearchSettingsModel(core: core)
        #expect(model.sources.map(\.name) == ["files", "snippets"])
        #expect(model.sources.map(\.isOff) == [false, true])
        #expect(model.sensitivity == "high")
        #expect(model.disabledItems.count == 2)
        #expect(model.disabledItems[1].isMissing)

        model.enableItem("apps:com.apple.Safari")
        #expect(core.state.withLock { $0.enabledCalls } == ["apps:com.apple.Safari"])
        #expect(model.disabledItems.map(\.itemKey) == ["apps:com.missing.App"])
    }

    @Test func searchPageTogglesOneSourceAndKeepsTheRest() {
        let core = FakeCore()
        core.state.withLock { state in
            state.rootSources = [
                RootSource(name: "files", title: "Files", isOff: false),
                RootSource(name: "snippets", title: "Snippets", isOff: false),
            ]
            state.settings["root.sources_off"] = "[\"unregistered-source\", \"snippets\"]"
        }
        let model = SearchSettingsModel(core: core)
        model.setSource("files", enabled: false)
        let afterOff = core.state.withLock { $0.settings["root.sources_off"] }
        #expect(afterOff == "[\"unregistered-source\", \"snippets\", \"files\"]")

        model.setSource("snippets", enabled: true)
        let afterOn = core.state.withLock { $0.settings["root.sources_off"] }
        #expect(afterOn == "[\"unregistered-source\", \"files\"]")
    }

    @Test func disabledPinsAreMarkedOnTheGeneralPage() {
        let core = FakeCore()
        core.state.withLock { state in
            state.pins = ["apps:com.apple.Safari", "apps:com.apple.Mail"]
            state.disabledItems = [
                DisabledItem(itemKey: "apps:com.apple.Safari", title: "Safari", kind: 0, isMissing: false)
            ]
        }
        let model = SettingsModel(
            core: core, loginItem: FakeLoginItem(), store: MemoryStore(), recorder: nil,
            sources: SettingsSources(appTitle: { id in
                id == "com.apple.Safari" ? "Safari" : (id == "com.apple.Mail" ? "Mail" : nil)
            })
        )
        #expect(model.pins.count == 2)
        #expect(model.pins[0].title == "Safari")
        #expect(model.pins[0].isDisabled)
        #expect(model.pins[1].title == "Mail")
        #expect(!model.pins[1].isDisabled)
        model.detach()
    }

    @Test func pinsLeadTheEmptyWindowAndAnswerCommandDigits() throws {
        let scratch = Scratch("pins-lead")
        let core = try Core(dataDirectory: scratch.url, features: [.rowControls]) { _ in }
        try core.appsSync([
            AppRecord(stableID: "com.apple.Safari", name: "Safari", launch: "com.apple.Safari")
        ])
        let qid = try core.addQuicklink(name: "Docs", urlTemplate: "https://example.com")
        let qkey = "quicklinks:\(qid)"
        try core.setPin("apps:com.apple.Safari", at: 0)
        try core.setPin("commands:system.lock", at: 1)
        try core.setPin(qkey, at: 2)

        let (block, sections) = try core.home(HomeRequest())
        #expect(sections.flashRows == 0)
        #expect(sections.pinned == 3)
        let rowBlock = CoreRowBlock(block)
        #expect((0..<3).compactMap { rowBlock.row(at: $0)?.title } == ["Safari", "Lock Screen", "Docs"])

        // ⌘2 activates the second pin (Lock Screen).
        let action = try core.activate(queryNo: block.queryNo, blockNo: block.blockNo, row: 1, pick: .primary)
        #expect(action == .system("lock"))

        // Disabling a pin hides it from the empty window while keeping it in pins().
        try core.disableItem("commands:system.lock")
        let (afterBlock, afterSections) = try core.home(HomeRequest())
        #expect(afterSections.pinned == 2)
        let afterRows = CoreRowBlock(afterBlock)
        #expect((0..<2).compactMap { afterRows.row(at: $0)?.title } == ["Safari", "Docs"])
        #expect(try core.pins() == ["apps:com.apple.Safari", "commands:system.lock", qkey])
    }
}
