import AppKit
import FlashCore
import Testing

@testable import FlashKit

/// Shows nothing: records what the controller asked for.
@MainActor
final class FakePresenter: PanelPresenter {
    let strategy = ActivationStrategy.a
    private(set) var shows = 0
    private(set) var hides = 0
    private(set) var openingHides: [String] = []

    func show(_ panel: NSPanel) { shows += 1 }
    func hide(_ panel: NSPanel) { hides += 1 }
    func hideForOpening(_ panel: NSPanel, stableID: String) { openingHides.append(stableID) }
    private(set) var childShows = 0
    private(set) var childHides = 0
    private(set) var childRefocus: [Bool] = []
    func showChild(_ child: NSWindow, of parent: NSWindow) { childShows += 1 }
    func hideChild(_ child: NSWindow, of parent: NSWindow, refocus: Bool) {
        childHides += 1
        childRefocus.append(refocus)
    }
}

/// A controller over a fake core whose panel is never ordered on screen.
@MainActor
struct ControllerFixture {
    let core = FakeCore()
    let performer = FakePerformer()
    let scheduler = ManualScheduler()
    let presenter = FakePresenter()
    let announcer = RecordingAnnouncer()
    let notifications = NotificationCenter()
    let log = RecordingLogSink()
    let session: SearchSession
    let controller: LauncherController

    init(probe: TimingProbe = TimingProbe(file: nil)) {
        session = SearchSession(core: core, performer: performer, scheduler: scheduler, log: log)
        controller = LauncherController(
            session: session,
            dependencies: LauncherDependencies(
                presenter: presenter, decorations: nil, announcer: announcer, probe: probe, log: log,
                scheduler: scheduler, notificationCenter: notifications))
        controller.frontAppName = { nil }
        controller.frontAppInfo = { nil }
    }

    var editor: NSTextView? { controller.content.field.currentEditor() as? NSTextView }

    func textChanged() {
        controller.controlTextDidChange(
            Notification(name: NSControl.textDidChangeNotification, object: controller.content.field))
    }
}

/// Records the edit actions that reach it through the responder chain.
@MainActor
final class RecordingResponder: NSView {
    private(set) var actions: [String] = []
    override var acceptsFirstResponder: Bool { true }
    @objc func cut(_ sender: Any?) { actions.append("cut:") }
    @objc func copy(_ sender: Any?) { actions.append("copy:") }
    @objc func paste(_ sender: Any?) { actions.append("paste:") }
    @objc override func selectAll(_ sender: Any?) { actions.append("selectAll:") }
    @objc func undo(_ sender: Any?) { actions.append("undo:") }
    @objc func redo(_ sender: Any?) { actions.append("redo:") }
}

private func commandKey(_ characters: String, shift: Bool = false) throws -> NSEvent {
    let flags: NSEvent.ModifierFlags = shift ? [.command, .shift] : [.command]
    return try #require(
        NSEvent.keyEvent(
            with: .keyDown, location: .zero, modifierFlags: flags, timestamp: 0, windowNumber: 0, context: nil,
            characters: characters, charactersIgnoringModifiers: characters, isARepeat: false, keyCode: 0))
}

@MainActor
@Suite struct KeyboardTests {
    @Test func editShortcutsReachTheFieldEditor() throws {
        let panel = LauncherPanel()
        let responder = RecordingResponder(frame: NSRect(x: 0, y: 0, width: 10, height: 10))
        panel.contentView?.addSubview(responder)
        #expect(panel.makeFirstResponder(responder))
        for key in ["v", "c", "x", "a", "z"] {
            #expect(panel.performKeyEquivalent(with: try commandKey(key)))
        }
        #expect(panel.performKeyEquivalent(with: try commandKey("z", shift: true)))
        #expect(responder.actions == ["paste:", "copy:", "cut:", "selectAll:", "undo:", "redo:"])
        // Caps Lock, and the keypad and function bits of an arrow key, do not change a command.
        #expect(PanelCommand.forKey(characters: "v", modifiers: [.command, .capsLock]) == .paste)
        #expect(PanelCommand.forKey(characters: "z", modifiers: [.command, .shift, .capsLock]) == .redo)
        #expect(PanelCommand.forKey(characters: "w", modifiers: [.command, .capsLock]) == .hide)
        #expect(
            PanelCommand.forKey(characters: "\u{F700}", modifiers: [.command, .option, .numericPad, .function])
                == .moveUp)
        // Other command keys become row shortcuts and return false when no row lists them.
        #expect(
            PanelCommand.forKey(characters: "j", modifiers: .command)
                == .rowShortcut(Shortcut(.letter("J"), hasPrimary: true)))
        #expect(
            PanelCommand.forKey(characters: "v", modifiers: [.command, .option])
                == .rowShortcut(Shortcut(.letter("V"), hasPrimary: true, hasAlt: true)))
        #expect(!panel.perform(.rowShortcut(Shortcut(.letter("J"), hasPrimary: true))))
    }

    @Test func commandQDoesNothingAndCommandWHides() throws {
        let panel = LauncherPanel()
        var hides = 0
        panel.onHideCommand = { hides += 1 }
        #expect(panel.performKeyEquivalent(with: try commandKey("q")))
        #expect(hides == 0)
        #expect(panel.performKeyEquivalent(with: try commandKey("w")))
        #expect(panel.performKeyEquivalent(with: try commandKey("h")))
        #expect(hides == 2)
    }

    @Test func markedTextIsNotSearchedUntilCommitted() throws {
        let fixture = ControllerFixture()
        fixture.controller.show()
        let editor = try #require(fixture.editor)
        editor.setMarkedText(
            "´", selectedRange: NSRange(location: 1, length: 0),
            replacementRange: NSRange(location: NSNotFound, length: 0))
        fixture.textChanged()
        #expect(fixture.core.searches.isEmpty)
        editor.unmarkText()
        if fixture.core.searches.isEmpty {
            fixture.textChanged()
        }
        #expect(fixture.core.searches.count == 1)
    }

    @Test func enterDuringCompositionGoesToTheInputMethod() throws {
        let fixture = ControllerFixture()
        fixture.controller.show()
        let editor = try #require(fixture.editor)
        editor.setMarkedText(
            "k", selectedRange: NSRange(location: 1, length: 0),
            replacementRange: NSRange(location: NSNotFound, length: 0))
        let field = fixture.controller.content.field
        for selector in [
            #selector(NSResponder.insertNewline(_:)), #selector(NSResponder.cancelOperation(_:)),
            #selector(NSResponder.moveDown(_:)),
        ] {
            #expect(fixture.controller.control(field, textView: editor, doCommandBy: selector) == false)
        }
        #expect(fixture.controller.isShown)
        editor.unmarkText()
        let typed = !field.stringValue.isEmpty
        #expect(
            fixture.controller.control(field, textView: editor, doCommandBy: #selector(NSResponder.cancelOperation(_:)))
        )
        // Typed text goes first; the next Esc hides.
        if typed {
            #expect(fixture.controller.isShown)
            #expect(field.stringValue.isEmpty)
            _ = fixture.controller.control(
                field, textView: editor, doCommandBy: #selector(NSResponder.cancelOperation(_:)))
        }
        #expect(!fixture.controller.isShown)
    }
}

private let wide = ScreenFrames(
    frame: CGRect(x: 0, y: 0, width: 1728, height: 1117), visibleFrame: CGRect(x: 0, y: 0, width: 1728, height: 1084))
private let second = ScreenFrames(
    frame: CGRect(x: 1728, y: 0, width: 2560, height: 1440),
    visibleFrame: CGRect(x: 1728, y: 60, width: 2560, height: 1355))

@MainActor
@Suite struct PanelTests {
    @Test func panelFrameUsesTheScreenUnderTheMouse() throws {
        let picked = try #require(
            panelScreen(screens: [wide, second], mouse: CGPoint(x: 2000, y: 500), mainScreen: wide))
        let frame = panelFrame(on: picked, height: PanelMetrics.height)
        #expect(frame.midX == second.visibleFrame.midX)
        #expect(frame.width == PanelMetrics.width)
        #expect(second.visibleFrame.contains(frame))
        let top = second.visibleFrame.maxY - second.visibleFrame.height * 0.25
        #expect(abs(frame.maxY - top) <= 1)
    }

    @Test func panelFrameFallsBackToMainScreen() throws {
        // An edge point outside every frame: the main screen ("Screen with key window") is used.
        let picked = try #require(
            panelScreen(screens: [wide, second], mouse: CGPoint(x: -5, y: 5000), mainScreen: second))
        let frame = panelFrame(on: picked, height: PanelMetrics.height)
        #expect(frame.midX == second.visibleFrame.midX)
        // Without a main screen, the first screen.
        let fallback = try #require(
            panelScreen(screens: [wide, second], mouse: CGPoint(x: -5, y: 5000), mainScreen: nil))
        let first = panelFrame(on: fallback, height: panelHeight(compact: true, grown: false))
        #expect(first.midX == wide.visibleFrame.midX)
        #expect(first.height == PanelMetrics.searchRowHeight)
    }

    @Test func panelFrameIsTheSameForEveryContent() {
        // The height depends on the mode and one flag, never on what the list shows.
        let expanded = panelFrame(on: wide, height: panelHeight(compact: false, grown: false))
        #expect(expanded == panelFrame(on: wide, height: panelHeight(compact: false, grown: true)))
        #expect(expanded.height == PanelMetrics.height)
        let grown = panelFrame(on: wide, height: panelHeight(compact: true, grown: true))
        #expect(grown == expanded)
        let bare = panelFrame(on: wide, height: panelHeight(compact: true, grown: false))
        #expect(bare.maxY == expanded.maxY, "compact grows down from the same top edge")
        #expect(bare.height == PanelMetrics.searchRowHeight)
    }

    @Test func aShortScreenMovesTheTopNotTheHeight() {
        // Room for the height but not below 25 %: the top moves up so the whole height fits.
        let short = ScreenFrames(
            frame: CGRect(x: 0, y: 0, width: 1280, height: 600),
            visibleFrame: CGRect(x: 0, y: 0, width: 1280, height: 575))
        let frame = panelFrame(on: short, height: PanelMetrics.height)
        #expect(frame.height == PanelMetrics.height)
        #expect(frame.minY == short.visibleFrame.minY)
        #expect(short.visibleFrame.contains(frame))
        // Shorter than the height itself: the work area's height, constant for that show.
        let tiny = ScreenFrames(
            frame: CGRect(x: 0, y: 0, width: 640, height: 300),
            visibleFrame: CGRect(x: 0, y: 0, width: 640, height: 300))
        let clamped = panelFrame(on: tiny, height: PanelMetrics.height)
        #expect(clamped.height == 300)
        #expect(tiny.visibleFrame.contains(clamped))
    }

    @Test func visibleRowsFollowTheHeight() {
        #expect(PanelMetrics.maxVisibleRows == Int(FlashTokens.Launcher.maxVisibleRows))
        #expect(PanelMetrics.height == CGFloat(FlashTokens.Launcher.height))
    }

    @Test func panelFrameClampsToSmallScreens() throws {
        let small = ScreenFrames(
            frame: CGRect(x: 0, y: 0, width: 640, height: 300),
            visibleFrame: CGRect(x: 0, y: 0, width: 640, height: 300))
        let picked = try #require(panelScreen(screens: [small], mouse: .zero, mainScreen: nil))
        let frame = panelFrame(on: picked, height: PanelMetrics.height)
        #expect(frame.width == 640 - 2 * PanelMetrics.screenMargin)
        #expect(frame.minY >= small.visibleFrame.minY)
        #expect(small.visibleFrame.contains(frame))
    }

    @Test func rowColorsFollowAppearance() throws {
        let row = ResultRowView(frame: NSRect(x: 0, y: 0, width: 300, height: 40))
        let cell = ResultCellView(frame: NSRect(x: 0, y: 0, width: 300, height: 40))
        cell.show(ResultRow(title: "Safari", kind: ResultRow.appKind), image: nil, folderText: "")
        let content = PanelContentView()
        // The colour the title is drawn with: its attributed foreground, resolved like a draw would.
        func titleColor() throws -> CGColor {
            let attribute = cell.title.attributedStringValue.attribute(.foregroundColor, at: 0, effectiveRange: nil)
            let color = try #require(attribute as? NSColor)
            var out: CGColor?
            cell.effectiveAppearance.performAsCurrentDrawingAppearance { out = color.cgColor }
            return try #require(out)
        }
        func resolve(_ name: NSAppearance.Name) throws -> [CGColor] {
            let appearance = try #require(NSAppearance(named: name))
            for view in [row, cell, content] as [NSView] {
                view.appearance = appearance
                view.viewDidChangeEffectiveAppearance()
            }
            return [
                try #require(row.resolvedFill), try titleColor(),
                try #require(content.resolvedRim),
            ]
        }
        let dark = try resolve(.darkAqua)
        let light = try resolve(.aqua)
        for (a, b) in zip(dark, light) {
            #expect(a == b, "single Obsidian Dark theme keeps dark tokens in every appearance")
        }
    }

    @Test func panelHidesOnResignKey() {
        let fixture = ControllerFixture()
        fixture.controller.show()
        #expect(fixture.controller.isShown)
        fixture.controller.windowDidResignKey(Notification(name: NSWindow.didResignKeyNotification))
        #expect(!fixture.controller.isShown)
        #expect(fixture.controller.lastHideReason == .resignKey)
        #expect(fixture.presenter.hides == 1)
    }

    @Test func sleepOrSessionResignHidesThePanel() async {
        let fixture = ControllerFixture()
        for name in [
            NSWorkspace.willSleepNotification, NSWorkspace.sessionDidResignActiveNotification,
            NSWorkspace.activeSpaceDidChangeNotification,
        ] {
            fixture.controller.show()
            fixture.notifications.post(name: name, object: nil)
            #expect(await eventually { !fixture.controller.isShown }, "\(name.rawValue)")
            #expect(fixture.controller.lastHideReason == .system)
        }
        fixture.controller.stop()
    }

    @Test func selectionChangeAnnouncesTheRowTitle() {
        let fixture = ControllerFixture()
        fixture.controller.show()
        fixture.controller.content.field.stringValue = "s"
        fixture.textChanged()
        fixture.session.deliver(FakeBlock(queryNo: 1, titles: ["Safari", "Slack"]))
        let field = fixture.controller.content.field
        let editor = NSTextView()
        #expect(fixture.controller.control(field, textView: editor, doCommandBy: #selector(NSResponder.moveDown(_:))))
        #expect(fixture.announcer.spoken == ["Slack"])
        #expect(fixture.controller.content.table.selectedRow == fixture.controller.layout.line(ofRow: 1))
    }

    @Test func nonAppRowsShowTheirSubtitleInTheGreySlot() throws {
        let fixture = ControllerFixture()
        fixture.controller.show()
        fixture.controller.content.field.stringValue = "saf"
        fixture.textChanged()
        fixture.session.deliver(
            FakeBlock(
                queryNo: 1,
                rows: [
                    ResultRow(title: "Safe Mode", subtitle: "Restart in Safe Mode", kind: ResultRow.commandKind),
                    ResultRow(
                        title: "Safari", subtitle: "ignored", iconKey: "com.apple.Safari", kind: ResultRow.appKind),
                ]))
        let table = fixture.controller.content.table
        let line = try #require(fixture.controller.layout.line(ofRow: 0))
        let command = try #require(fixture.controller.tableView(table, viewFor: nil, row: line) as? ResultCellView)
        #expect(command.folder.stringValue == "Restart in Safe Mode")
        // An app row shows its folder (none without the icon cache), never the subtitle.
        let appLine = try #require(fixture.controller.layout.line(ofRow: 1))
        let app = try #require(fixture.controller.tableView(table, viewFor: nil, row: appLine) as? ResultCellView)
        #expect(app.folder.stringValue == "")
    }

    @Test func doubleActionActivatesTheRowItsSenderReportsClicked() throws {
        let fixture = ControllerFixture()
        fixture.controller.show()
        fixture.controller.content.field.stringValue = "s"
        fixture.textChanged()
        fixture.session.deliver(FakeBlock(queryNo: 1, titles: ["Safari", "Slack"]))
        let table = fixture.controller.content.table
        let action = try #require(table.doubleAction)
        #expect(table.target === fixture.controller)
        let sender = ClickedTable()
        // A double-click outside the rows does nothing.
        sender.clicked = -1
        #expect(NSApp.sendAction(action, to: table.target, from: sender))
        #expect(fixture.core.state.withLock { $0.activations.isEmpty })
        sender.clicked = fixture.controller.layout.line(ofRow: 1) ?? -1
        #expect(NSApp.sendAction(action, to: table.target, from: sender))
        #expect(fixture.core.state.withLock { $0.activations.map(\.row) } == [1])
    }

    @Test func panelClipsItsContentToTheRoundedRimAndDrawsIt() throws {
        let content = PanelContentView()
        for name in [NSAppearance.Name.aqua, .darkAqua] {
            content.appearance = NSAppearance(named: name)
            content.viewDidChangeEffectiveAppearance()
            let body = try #require(content.subviews.first)
            body.layoutSubtreeIfNeeded()
            body.displayIfNeeded()
            let layer = try #require(body.layer)
            #expect(layer.cornerRadius == PanelMetrics.cornerRadius)
            // The footer's bar and every other subview are clipped to the rounded corners.
            #expect(layer.masksToBounds)
            #expect(layer.borderWidth == 1)
            #expect(layer.borderColor == content.resolvedRim, "\(name.rawValue)")
        }
    }

    // Layer colours are fixed CGColors: a view that drops its appearance hook keeps the old
    // theme's fills and strokes after a switch at run time, which nothing else would catch.
    @Test func layerColorsFollowARuntimeAppearanceSwitch() throws {
        let content = PanelContentView()
        let actions = ActionListView(announcer: nil)
        let keycap = KeycapView("K")
        keycap.frame = NSRect(x: 0, y: 0, width: 24, height: 20)
        // In the panel a keycap inherits its appearance from the footer, never has its own.
        let footer = NSView(frame: keycap.frame)
        footer.wantsLayer = true
        footer.addSubview(keycap)
        func tree(_ view: NSView) -> [NSView] { [view] + view.subviews.flatMap(tree) }
        func token(_ color: NSColor, _ name: NSAppearance.Name) throws -> CGColor {
            let appearance = try #require(NSAppearance(named: name))
            var out: CGColor?
            appearance.performAsCurrentDrawingAppearance { out = color.cgColor }
            return try #require(out)
        }
        var seen: [NSAppearance.Name: [CGColor?]] = [:]
        // Back to light last: a hook that only ran once would leave the dark colours.
        for name in [NSAppearance.Name.aqua, .darkAqua, .aqua] {
            for root in [content, actions, footer] as [NSView] {
                root.appearance = NSAppearance(named: name)
                // AppKit sends this to every view whose effective appearance changed.
                for view in tree(root) { view.viewDidChangeEffectiveAppearance() }
                root.layoutSubtreeIfNeeded()
                // Off screen nothing walks the tree; a window's display pass reaches every view
                // marked as needing display, and only those.
                for view in tree(root) { view.displayIfNeeded() }
            }
            let divider = try token(FlashColor.strokeDivider, name)
            for line in [content.fieldSeparator, content.footerSeparator, content.footerDivider, actions.divider] {
                #expect(line.layer?.backgroundColor == divider, "divider, \(name.rawValue)")
            }
            // The list's surface is its glass: the layer stays clear and the fill inside the glass
            // is the launcher glass's own, re-resolved on every switch.
            #expect(actions.layer?.backgroundColor == FlashColor.clearCGColor, "\(name.rawValue)")
            let actionsFill = try #require(actions.backdrop.resolvedFill.flatMap { NSColor(cgColor: $0) })
            #expect(actionsFill.alphaComponent == LauncherGlass.actionsFillAlpha, "\(name.rawValue)")
            let actionsRGB = try #require(actionsFill.usingColorSpace(.sRGB))
            #expect(actionsRGB.brightnessComponent == 0, "black, \(name.rawValue)")
            #expect(actions.layer?.borderColor == (try token(FlashColor.strokeOverlay, name)), "\(name.rawValue)")
            #expect(
                keycap.layer?.backgroundColor == FlashColor.keycapBackground(elevated: true, for: keycap),
                "\(name.rawValue)")
            #expect(
                keycap.layer?.borderColor == FlashColor.keycapBorder(elevated: true, for: keycap), "\(name.rawValue)")
            seen[name] = [
                actions.layer?.backgroundColor, keycap.layer?.backgroundColor, actions.divider.layer?.backgroundColor,
            ]
        }
        // The display pass above cannot tell whether the keycap asked to be redrawn, so that outcome
        // is checked on its own, in a window that is never ordered in: after an appearance change
        // the keycap needs display. NSView's own hook (the `super` call) already marks it, so this
        // also passes without the keycap's `needsDisplay = true`; it pins the outcome, not that line.
        let window = NSWindow(contentRect: footer.frame, styleMask: .borderless, backing: .buffered, defer: true)
        window.isReleasedWhenClosed = false
        window.contentView = footer
        footer.displayIfNeeded()
        keycap.needsDisplay = false
        keycap.viewDidChangeEffectiveAppearance()
        #expect(keycap.needsDisplay)
        // Single Obsidian Dark theme resolves identical dark layer colours under both appearances.
        #expect(seen[.aqua] == seen[.darkAqua])
    }
}

/// A table whose clicked row the test sets, as a real double-click would.
@MainActor
final class ClickedTable: NSTableView {
    var clicked = -1
    override var clickedRow: Int { clicked }
}

@MainActor
@Suite struct FrameProbeTests {
    /// A panel hidden before its first frame never ticks its display link; left waiting, that link
    /// would fire at the next show and write the old press time with the new frame.
    @Test func hideDropsAShowLineThatHasNoFrameYet() throws {
        let scratch = Scratch("frame-probe")
        let file = scratch.url.appending(path: "timing.log")
        let probe = TimingProbe(file: file)
        let fixture = ControllerFixture(probe: probe)
        fixture.controller.show()
        #expect(probe.pendingFrameCount == 1, "a panel off screen gets no frame")
        fixture.controller.hide(.escape)
        #expect(probe.pendingFrameCount == 0)
        fixture.controller.show()
        #expect(probe.pendingFrameCount == 1)
        fixture.controller.hide(.escape)
    }
}
