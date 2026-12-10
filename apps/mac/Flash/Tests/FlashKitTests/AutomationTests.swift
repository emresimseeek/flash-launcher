import AppKit
import Carbon
import CoreServices
import FlashCore
import Foundation
import Testing

@testable import FlashKit

@MainActor
@Suite struct AutomationChannelTests {
    private let knownPanes = PaneNames.forVersion(
        OperatingSystemVersion(majorVersion: 27, minorVersion: 1, patchVersion: 0))
    private let genericPanes26 = PaneNames.forVersion(
        OperatingSystemVersion(majorVersion: 26, minorVersion: 4, patchVersion: 0))
    private let genericPanes273 = PaneNames.forVersion(
        OperatingSystemVersion(majorVersion: 27, minorVersion: 3, patchVersion: 0))

    @Test func aConsentReadRunsOffTheMainThread() async {
        let platform = FakePlatform()
        platform.permissionStatuses.withLock { $0[LiveSystemRunner.finderTrash.eventID] = 0 }
        let reader = ConsentReader(platform: platform, scheduler: ManualScheduler(), log: RecordingLogSink())
        var reading: ConsentReading?
        reader.read(LiveSystemRunner.finderTrash) { reading = $0 }
        #expect(await eventually { reading != nil })
        #expect(reading?.state == .allowed)
        #expect(platform.recorded.mainThread["permission"] == false)
    }

    @Test func aConsentReadPastItsDeadlineReportsNoAnswer() async {
        let platform = FakePlatform()
        let gate = DispatchSemaphore(value: 0)
        platform.permissionGate.withLock { $0 = gate }
        let scheduler = ManualScheduler()
        let reader = ConsentReader(platform: platform, scheduler: scheduler, log: RecordingLogSink())
        var reading: ConsentReading?
        reader.read(LiveSystemRunner.finderTrash) { reading = $0 }
        #expect(await eventually { !platform.recorded.permissionCalls.isEmpty })
        scheduler.advance(by: ConsentReader.consentReadDeadline)
        #expect(reading?.state == .noAnswer)
        gate.signal()
    }

    @Test func aLateAnswerIsDropped() async {
        let platform = FakePlatform()
        let gate = DispatchSemaphore(value: 0)
        platform.permissionGate.withLock { $0 = gate }
        let scheduler = ManualScheduler()
        let log = RecordingLogSink()
        let reader = ConsentReader(platform: platform, scheduler: scheduler, log: log)
        var completions: [ConsentState] = []
        reader.read(LiveSystemRunner.finderTrash) { completions.append($0.state) }
        #expect(await eventually { !platform.recorded.permissionCalls.isEmpty })
        scheduler.advance(by: ConsentReader.consentReadDeadline)
        #expect(completions == [.noAnswer])
        gate.signal()
        #expect(await eventually { reader.lateAnswerCount == 1 })
        #expect(completions == [.noAnswer])
        #expect(log.count { $0.contains("automation late answers=1") } == 1)
    }

    @Test func anAbandonedReadStartsNoSecondCall() async {
        let platform = FakePlatform()
        let gate = DispatchSemaphore(value: 0)
        platform.permissionGate.withLock { $0 = gate }
        let scheduler = ManualScheduler()
        let reader = ConsentReader(platform: platform, scheduler: scheduler, log: RecordingLogSink())
        var first: ConsentState?
        reader.read(LiveSystemRunner.finderTrash) { first = $0.state }
        #expect(await eventually { !platform.recorded.permissionCalls.isEmpty })
        scheduler.advance(by: ConsentReader.consentReadDeadline)
        #expect(first == .noAnswer)

        var second: ConsentState?
        reader.read(LiveSystemRunner.finderTrash) { second = $0.state }
        #expect(second == .noAnswer)
        #expect(platform.recorded.permissionCalls.count == 1)
        gate.signal()
    }

    @Test func readsOfOneKeyShareOneCall() async {
        let platform = FakePlatform()
        let gate = DispatchSemaphore(value: 0)
        platform.permissionGate.withLock { $0 = gate }
        platform.permissionStatuses.withLock { $0[LiveSystemRunner.finderTrash.eventID] = 0 }
        let reader = ConsentReader(platform: platform, scheduler: ManualScheduler(), log: RecordingLogSink())
        var first: ConsentState?
        var second: ConsentState?
        reader.read(LiveSystemRunner.finderTrash) { first = $0.state }
        #expect(await eventually { !platform.recorded.permissionCalls.isEmpty })
        reader.read(LiveSystemRunner.finderTrash) { second = $0.state }
        gate.signal()
        #expect(await eventually { first != nil && second != nil })
        #expect(first == .allowed && second == .allowed)
        #expect(platform.recorded.permissionCalls.count == 1)
    }

    @Test func aStoppedTargetIsNeverAsked() {
        let platform = FakePlatform()
        platform.runningBundles.withLock { $0 = [] }
        let reader = ConsentReader(platform: platform, scheduler: ManualScheduler(), log: RecordingLogSink())
        var state: ConsentState?
        reader.read(LiveSystemRunner.finderTrash) { state = $0.state }
        #expect(state == .notRunning)
        #expect(platform.recorded.permissionCalls.isEmpty)
    }

    @Test func consentCodesMapToStates() {
        #expect(ConsentState(status: 0) == .allowed)
        #expect(ConsentState(status: Int32(errAEEventNotPermitted)) == .denied)
        #expect(ConsentState(status: Int32(errAEEventWouldRequireUserConsent)) == .notAsked)
        #expect(ConsentState(status: Int32(procNotFound)) == .notRunning)
        #expect(ConsentState(status: -50) == .failed(-50))
    }

    @Test func anAskOutlivesTheReadDeadline() async {
        let platform = FakePlatform()
        let gate = DispatchSemaphore(value: 0)
        platform.permissionGate.withLock { $0 = gate }
        let scheduler = ManualScheduler()
        let reader = ConsentReader(platform: platform, scheduler: scheduler, log: RecordingLogSink())
        var state: ConsentState?
        reader.ask(LiveSystemRunner.finderTrash) { state = $0.state }
        #expect(await eventually { !platform.recorded.permissionCalls.isEmpty })
        scheduler.advance(by: ConsentReader.consentReadDeadline)
        #expect(state == nil)
        scheduler.advance(by: ConsentReader.consentAskDeadline)
        #expect(state == .noAnswer)
        gate.signal()
    }

    @Test func aSendToAStoppedAppIsNotSent() {
        let platform = FakePlatform()
        platform.runningBundles.withLock { $0 = [] }
        let channel = AppleEventChannel(platform: platform, scheduler: ManualScheduler())
        var outcome: SendOutcome?
        channel.send(LiveSystemRunner.finderTrash, startsWithoutWindow: false) { outcome = $0 }
        #expect(outcome == .notRunning)
        #expect(platform.recorded.events.isEmpty)
        #expect(platform.recorded.startedHidden.isEmpty)
    }

    @Test func onlyMarkedEntriesStartAndAlwaysHidden() {
        let background = AutomationTarget.all.filter(\.canStartHidden).map(\.id)
        #expect(background == [AutomationTarget.systemEventsID, AutomationTarget.notesID])
        let systemConfig = MacAppleEventPlatform.hiddenOpenConfiguration()
        #expect(systemConfig.activates == false)
        let notesTarget = AutomationTarget.byID(AutomationTarget.notesID)
        #expect(notesTarget?.startsWithoutWindow == false)
        #expect(notesTarget?.startsHiddenOnRequest == true)
        #expect(notesTarget?.sendLane == .own)
        let notesConfig = MacAppleEventPlatform.hiddenOpenConfiguration(
            hides: notesTarget?.hidesWhenStarted ?? false,
            addsToRecentItems: notesTarget?.addsToRecentItemsOnStart ?? true)
        #expect(notesConfig.activates == false)
        #expect(notesConfig.hides == true)
        #expect(notesConfig.addsToRecentItems == false)
    }

    @Test func sendsUseTheNamedTimeout() {
        #expect(MacAppleEventPlatform.appleEventTimeoutSeconds == 30)
    }

    @Test func refusedTextsNameThePaneOfThisMacOS() throws {
        let finder = try #require(AutomationTarget.byID(AutomationTarget.finderID))
        let power = try #require(AutomationTarget.byID(AutomationTarget.loginwindowID))

        #expect(
            AutomationText.deniedStatus(target: finder, panes: knownPanes)
                == "Flash needs permission to control Finder: System Settings > Privacy & Security > Automation")
        #expect(
            AutomationText.deniedStatus(target: power, panes: knownPanes)
                == "Flash needs permission to restart, shut down or log out: System Settings > Privacy & Security > Automation"
        )
        for generic in [genericPanes26, genericPanes273] {
            let finderText = AutomationText.deniedStatus(target: finder, panes: generic)
            let powerText = AutomationText.deniedStatus(target: power, panes: generic)
            #expect(finderText == "Flash needs permission to control Finder: allow it in Privacy & Security settings")
            #expect(
                powerText
                    == "Flash needs permission to restart, shut down or log out: allow it in Privacy & Security settings"
            )
            #expect(!finderText.contains("> Privacy & Security settings"))
            #expect(!powerText.contains("> Privacy & Security settings"))
            #expect(
                AutomationText.pageFooter(panes: generic)
                    == "Flash lists only the apps its commands use. Privacy & Security settings hold every app's switch."
            )
            #expect(
                AutomationText.deniedSheetBody(commandTitle: "Empty Trash", target: finder, panes: generic)
                    == "Empty Trash needs it. Switch Flash's Finder on in Privacy & Security settings.")
            #expect(
                AutomationText.deniedSheetBody(commandTitle: "Restart", target: power, panes: generic)
                    == "Restart needs it. Allow it for Flash in Privacy & Security settings.")
        }
        #expect(
            AutomationText.pageFooter(panes: knownPanes)
                == "Flash lists only the apps its commands use. System Settings > Privacy & Security > Automation holds every app's switch."
        )
        #expect(AutomationText.deniedSheetTitle(target: finder) == "Flash may not control Finder")
        #expect(AutomationText.deniedSheetTitle(target: power) == "Flash may not restart, shut down or log out")
        #expect(
            AutomationText.deniedSheetBody(commandTitle: "Empty Trash", target: finder, panes: knownPanes)
                == "Empty Trash needs it. Switch Flash's Finder on in System Settings > Privacy & Security > Automation."
        )
        #expect(
            AutomationText.deniedSheetBody(commandTitle: "Restart", target: power, panes: knownPanes)
                == "Restart needs it. Allow it for Flash in System Settings > Privacy & Security > Automation.")
        #expect(
            AutomationText.rowNote(for: .denied, target: power, panes: knownPanes)
                == "Allow restart, shut down and log out for Flash in Automation")
        #expect(!AutomationText.deniedSheetTitle(target: power).contains("the system"))
    }

    @Test func theProbeLineReadsThroughTheReader() async {
        let platform = FakePlatform()
        let gate = DispatchSemaphore(value: 0)
        platform.permissionGate.withLock { $0 = gate }
        let scheduler = ManualScheduler()
        let reader = ConsentReader(platform: platform, scheduler: scheduler, log: RecordingLogSink())
        var line: String?
        reader.probeLine { line = $0 }
        #expect(await eventually { !platform.recorded.permissionCalls.isEmpty })
        scheduler.advance(by: ConsentReader.consentReadDeadline)
        #expect(line == "automation finder=none restart=none shut_down=none log_out=none dark_mode=none")
        for _ in 0..<5 { gate.signal() }
    }

    @Test func automationLogsNameNoTarget() async {
        let platform = FakePlatform()
        platform.permissionStatuses.withLock {
            $0[LiveSystemRunner.finderTrash.eventID] = Int32(errAEEventNotPermitted)
        }
        let log = RecordingLogSink()
        let reader = ConsentReader(platform: platform, scheduler: ManualScheduler(), log: log)
        var done = false
        reader.read(LiveSystemRunner.finderTrash) { _ in done = true }
        #expect(await eventually { done })
        let forbidden = ["finder", "Finder", "com.apple.finder", "system_events", "System Events", "loginwindow"]
        for word in forbidden {
            #expect(log.count { $0.contains(word) } == 0, "log leaked \(word)")
        }
    }

    @Test func noOverrideOutsideTimingMode() {
        let defaults = DataPaths(dataFolder: URL(filePath: "/d"), cache: URL(filePath: "/c"))
        let plain = DataPaths.resolve(arguments: ["Flash", "--automation-override", "denied"], defaults: defaults)
        #expect(plain.switches.automationOverride == nil)
        let timed = DataPaths.resolve(
            arguments: ["Flash", "--timing-file", "/t", "--automation-override", "denied"], defaults: defaults)
        #expect(timed.switches.automationOverride == .denied)
    }

    @Test func darkModeReadsThenWritesTheOpposite() async {
        let platform = FakePlatform()
        platform.sendReplies.withLock {
            $0[AEEventID(kAEGetData)] = AppleEventReply(status: 0, boolean: true)
            $0[AEEventID(kAESetData)] = AppleEventReply(status: 0, boolean: nil)
        }
        let appearance = SystemAppearance(
            channel: AppleEventChannel(platform: platform, scheduler: ManualScheduler()), panes: knownPanes)
        var outcome: SystemCommandOutcome?
        appearance.toggleDarkMode { outcome = $0 }
        #expect(await eventually { outcome != nil })
        #expect(outcome == .succeeded)
        let events = platform.recorded.events
        #expect(events.count == 2)
        #expect(events[0].eventID == AEEventID(kAEGetData))
        #expect(events[1].eventID == AEEventID(kAESetData))
        #expect(events[1].parameters[FourCharCode(keyAEData)] == .boolean(false))
    }

    @Test func aReplyWithoutABooleanSetsNothing() async {
        let platform = FakePlatform()
        platform.sendReplies.withLock {
            $0[AEEventID(kAEGetData)] = AppleEventReply(status: 0, boolean: nil)
        }
        let appearance = SystemAppearance(
            channel: AppleEventChannel(platform: platform, scheduler: ManualScheduler()), panes: knownPanes)
        var outcome: SystemCommandOutcome?
        appearance.toggleDarkMode { outcome = $0 }
        #expect(await eventually { outcome != nil })
        #expect(outcome == .failed("Toggle Dark Mode failed (error 0)"))
        #expect(platform.recorded.events.count == 1)
    }

    @Test func darkModeAddressesAppearancePreferences() throws {
        let target = try #require(AutomationTarget.byID(AutomationTarget.systemEventsID))
        let getRequest = try #require(target.features.first { $0.request.eventID == AEEventID(kAEGetData) }?.request)
        var setRequest = try #require(target.features.first { $0.request.eventID == AEEventID(kAESetData) }?.request)
        setRequest.parameters[FourCharCode(keyAEData)] = .boolean(true)

        let getEvent = try #require(MacAppleEventPlatform.makeEventDescriptor(for: getRequest))
        #expect(getEvent.eventClass == AEEventClass(kAECoreSuite))
        #expect(getEvent.eventID == AEEventID(kAEGetData))
        let direct = try #require(getEvent.paramDescriptor(forKeyword: AEKeyword(keyDirectObject)))
        #expect(direct.descriptorType == DescType(typeObjectSpecifier))
        let outerData = try #require(direct.forKeyword(AEKeyword(keyAEKeyData)))
        #expect(outerData.typeCodeValue == fourCharCode("thme"))
        let inner = try #require(direct.forKeyword(AEKeyword(keyAEContainer)))
        let innerData = try #require(inner.forKeyword(AEKeyword(keyAEKeyData)))
        #expect(innerData.typeCodeValue == fourCharCode("aprp"))

        let setEvent = try #require(MacAppleEventPlatform.makeEventDescriptor(for: setRequest))
        #expect(setEvent.eventID == AEEventID(kAESetData))
        let dataParam = try #require(setEvent.paramDescriptor(forKeyword: AEKeyword(keyAEData)))
        #expect(dataParam.booleanValue == true)
    }

    @Test func aStoppedSystemEventsStartsHiddenFirst() async {
        let platform = FakePlatform()
        platform.runningBundles.withLock { $0 = [] }
        platform.sendReplies.withLock {
            $0[AEEventID(kAEGetData)] = AppleEventReply(status: 0, boolean: false)
            $0[AEEventID(kAESetData)] = AppleEventReply(status: 0, boolean: nil)
        }
        let appearance = SystemAppearance(
            channel: AppleEventChannel(platform: platform, scheduler: ManualScheduler()), panes: knownPanes)
        var outcome: SystemCommandOutcome?
        appearance.toggleDarkMode { outcome = $0 }
        #expect(await eventually { outcome != nil })
        #expect(outcome == .succeeded)
        #expect(platform.recorded.startedHidden == ["com.apple.systemevents"])
        #expect(platform.recorded.events.count == 2)
        #expect(platform.recorded.events[1].parameters[FourCharCode(keyAEData)] == .boolean(true))
    }

    @Test func systemEventsThatDoesNotStartFailsTheCommand() async {
        let platform = FakePlatform()
        platform.runningBundles.withLock { $0 = [] }
        platform.deferStartHidden.withLock { $0 = true }
        let scheduler = ManualScheduler()
        let appearance = SystemAppearance(
            channel: AppleEventChannel(platform: platform, scheduler: scheduler), panes: knownPanes)
        var outcome: SystemCommandOutcome?
        appearance.toggleDarkMode { outcome = $0 }
        scheduler.advance(by: AppleEventChannel.hiddenStartDeadline)
        #expect(outcome == .failed(AutomationText.didNotStart))
        #expect(platform.recorded.events.isEmpty)
    }

    @Test func aJustStartedAppThatIsNotReadyReadsDidNotStart() async {
        for code in [Int32(procNotFound), Int32(connectionInvalid)] {
            let platform = FakePlatform()
            platform.runningBundles.withLock { $0 = [] }
            platform.sendReplies.withLock {
                $0[AEEventID(kAEGetData)] = AppleEventReply(status: code, boolean: nil)
            }
            let appearance = SystemAppearance(
                channel: AppleEventChannel(platform: platform, scheduler: ManualScheduler()), panes: knownPanes)
            var outcome: SystemCommandOutcome?
            appearance.toggleDarkMode { outcome = $0 }
            #expect(await eventually { outcome != nil })
            #expect(outcome == .failed(AutomationText.didNotStart))
        }
    }

    @Test func decodeReplyEventHonorsKeyErrorNumberBeforeDirectObject() {
        let makeReply: (Int32?, NSAppleEventDescriptor?) -> NSAppleEventDescriptor = { errCode, directObj in
            let event = NSAppleEventDescriptor.appleEvent(
                withEventClass: AEEventClass(kCoreEventClass),
                eventID: AEEventID(kAEAnswer),
                targetDescriptor: nil,
                returnID: AEReturnID(kAutoGenerateReturnID),
                transactionID: AETransactionID(kAnyTransactionID))
            if let errCode {
                event.setParam(NSAppleEventDescriptor(int32: errCode), forKeyword: AEKeyword(keyErrorNumber))
            }
            if let directObj {
                event.setParam(directObj, forKeyword: AEKeyword(keyDirectObject))
            }
            return event
        }

        let showErr = makeReply(Int32(errAENoSuchObject), nil)
        #expect(
            MacAppleEventPlatform.decodeReplyEvent(showErr, expected: .none)
                == AppleEventReply(status: Int32(errAENoSuchObject)))

        let listErr = makeReply(Int32(errAENoSuchObject), NSAppleEventDescriptor.list())
        #expect(
            MacAppleEventPlatform.decodeReplyEvent(listErr, expected: .listOf(.text))
                == AppleEventReply(status: Int32(errAENoSuchObject)))

        // Non-zero keyErrorNumber takes precedence even when a valid direct object is present.
        let textWithErr = makeReply(Int32(errAENoSuchObject), NSAppleEventDescriptor(string: "ignored"))
        #expect(
            MacAppleEventPlatform.decodeReplyEvent(textWithErr, expected: .text)
                == AppleEventReply(status: Int32(errAENoSuchObject)))

        // keyErrorNumber == 0 decodes keyDirectObject normally.
        let zeroErrList = NSAppleEventDescriptor.list()
        zeroErrList.insert(NSAppleEventDescriptor(string: "ok"), at: 1)
        let okReply = makeReply(0, zeroErrList)
        #expect(
            MacAppleEventPlatform.decodeReplyEvent(okReply, expected: .listOf(.text))
                == AppleEventReply(status: 0, list: [.text("ok")]))

        // Missing/null direct objects and elements decode as empty list / .missing, while wrong
        // non-missing types remain rejected.
        let missing = NSAppleEventDescriptor(typeCode: OSType(cMissingValue))
        let null = NSAppleEventDescriptor.null()
        #expect(
            MacAppleEventPlatform.decodeReply(directObject: missing, expected: .listOf(.text))
                == AppleEventReply(status: 0, list: []))
        #expect(
            MacAppleEventPlatform.decodeReply(directObject: null, expected: .listOf(.date))
                == AppleEventReply(status: 0, list: []))

        let nonMissingWrongType = NSAppleEventDescriptor.list()
        nonMissingWrongType.insert(NSAppleEventDescriptor(typeCode: fourCharCode("ABCD")), at: 1)
        #expect(
            MacAppleEventPlatform.decodeReply(directObject: nonMissingWrongType, expected: .listOf(.text)).status
                == Int32(errAECoercionFail))
    }
}

@MainActor
@Suite struct AppActionsUITests {
    private let knownPanes = PaneNames.forVersion(
        OperatingSystemVersion(majorVersion: 27, minorVersion: 1, patchVersion: 0))

    private func listedCommands(includeDarkMode: Bool = true) -> [CommandEntry] {
        var entries = [
            CommandEntry(
                itemKey: "commands:system.empty_trash", title: "Empty Trash", iconKey: "system.empty_trash",
                accessory: "")
        ]
        if includeDarkMode {
            entries.append(
                CommandEntry(
                    itemKey: "commands:system.toggle_dark_mode", title: "Toggle Dark Mode",
                    iconKey: "system.toggle_dark_mode", accessory: ""))
        }
        return entries
    }

    @Test func thePageReadsOnlyWhileShownAndOnBecomeActive() async {
        let platform = FakePlatform()
        platform.permissionStatuses.withLock {
            $0[LiveSystemRunner.finderTrash.eventID] = 0
            $0[AEEventID(kAEGetData)] = 0
            $0[AEEventID(kAESetData)] = 0
            $0[AEEventID(kAEOpenDocuments)] = 0
        }
        let center = NotificationCenter()
        let scheduler = ManualScheduler()
        let reader = ConsentReader(platform: platform, scheduler: scheduler, log: RecordingLogSink())
        let channel = AppleEventChannel(platform: platform, scheduler: scheduler)
        let model = AppActionsSettingsModel(
            listedCommands: { self.listedCommands() },
            reader: reader, channel: channel, prompts: nil, panes: knownPanes,
            notificationCenter: center)
        #expect(platform.recorded.permissionCalls.isEmpty)

        model.onAppear()
        #expect(await eventually { model.rows.allSatisfy { $0.phase == .resolved(.allowed) } })
        let callsAfterAppear = platform.recorded.permissionCalls.count
        #expect(callsAfterAppear == 5)

        center.post(name: NSApplication.didBecomeActiveNotification, object: nil)
        #expect(await eventually { platform.recorded.permissionCalls.count == 10 })

        model.onDisappear()
        center.post(name: NSApplication.didBecomeActiveNotification, object: nil)
        #expect(platform.recorded.permissionCalls.count == 10)
    }

    @Test func aRowShowsItsFirstApplyingState() {
        #expect(AppActionsRow.combinedState(from: [.allowed, .denied]) == .denied)
        #expect(AppActionsRow.combinedState(from: [.allowed, .notAsked]) == .notAsked)
        #expect(AppActionsRow.combinedState(from: [.notRunning, .noAnswer]) == .noAnswer)
        #expect(AppActionsRow.combinedState(from: [.allowed, .failed(-50)]) == .failed(-50))
        #expect(AppActionsRow.combinedState(from: [.allowed, .notRunning]) == .notRunning)
        #expect(AppActionsRow.combinedState(from: [.allowed, .allowed]) == .allowed)
    }

    @Test func allowIsOfferedWhenNotAskedOrOnAStoppedBackgroundApp() throws {
        let finder = try #require(AutomationTarget.byID(AutomationTarget.finderID))
        let systemEvents = try #require(AutomationTarget.byID(AutomationTarget.systemEventsID))
        var finderRow = AppActionsRow(
            target: finder, featuresText: "Empty Trash", phase: .resolved(.notAsked), eventStates: [:])
        #expect(finderRow.showsAllowButton)
        finderRow.phase = .resolved(.notRunning)
        #expect(!finderRow.showsAllowButton)
        finderRow.phase = .resolved(.denied)
        #expect(!finderRow.showsAllowButton)

        var seRow = AppActionsRow(
            target: systemEvents, featuresText: "Toggle Dark Mode", phase: .resolved(.notRunning), eventStates: [:])
        #expect(seRow.showsAllowButton)
        seRow.phase = .resolved(.allowed)
        #expect(!seRow.showsAllowButton)
    }

    @Test func aTargetWithoutListedCommandsIsHidden() {
        let platform = FakePlatform()
        let scheduler = ManualScheduler()
        let model = AppActionsSettingsModel(
            listedCommands: { self.listedCommands(includeDarkMode: false) },
            reader: ConsentReader(platform: platform, scheduler: scheduler, log: RecordingLogSink()),
            channel: AppleEventChannel(platform: platform, scheduler: scheduler),
            prompts: nil, panes: knownPanes)
        #expect(model.rows.map(\.id) == [AutomationTarget.finderID])
    }

    @Test func aPageReadNeverStartsAnApp() async {
        let platform = FakePlatform()
        platform.runningBundles.withLock { $0 = [] }
        let scheduler = ManualScheduler()
        let model = AppActionsSettingsModel(
            listedCommands: { self.listedCommands() },
            reader: ConsentReader(platform: platform, scheduler: scheduler, log: RecordingLogSink()),
            channel: AppleEventChannel(platform: platform, scheduler: scheduler),
            prompts: nil, panes: knownPanes)
        model.onAppear()
        #expect(await eventually { model.rows.allSatisfy { $0.phase == .resolved(.notRunning) } })
        #expect(platform.recorded.startedHidden.isEmpty)
    }

    @Test func openAutomationSettingsOpensThePaneOfThisMacOS() {
        var opened: [URL] = []
        let platform = FakePlatform()
        let scheduler = ManualScheduler()
        let model = AppActionsSettingsModel(
            listedCommands: { self.listedCommands() },
            reader: ConsentReader(platform: platform, scheduler: scheduler, log: RecordingLogSink()),
            channel: AppleEventChannel(platform: platform, scheduler: scheduler),
            prompts: nil, panes: knownPanes, openURL: { opened.append($0) })
        model.openAutomationSettings()
        #expect(opened == [knownPanes.automationURL])
    }

    @Test func allowAsksOncePerTargetThenReadsTheRest() async {
        let platform = FakePlatform()
        platform.permissionStatuses.withLock {
            $0[AEEventID(kAEGetData)] = Int32(errAEEventWouldRequireUserConsent)
            $0[AEEventID(kAESetData)] = Int32(errAEEventWouldRequireUserConsent)
        }
        let scheduler = ManualScheduler()
        let model = AppActionsSettingsModel(
            listedCommands: { self.listedCommands() },
            reader: ConsentReader(platform: platform, scheduler: scheduler, log: RecordingLogSink()),
            channel: AppleEventChannel(platform: platform, scheduler: scheduler),
            prompts: nil, panes: knownPanes)
        model.onAppear()
        #expect(await eventually { model.rows.allSatisfy { $0.phase == .resolved(.notAsked) } })

        platform.permissionStatuses.withLock {
            $0[AEEventID(kAEGetData)] = 0
            $0[AEEventID(kAESetData)] = Int32(errAEEventWouldRequireUserConsent)
        }
        model.allow(targetID: AutomationTarget.systemEventsID)
        #expect(
            await eventually {
                let row = model.rows.first { $0.id == AutomationTarget.systemEventsID }
                return row?.phase == .resolved(.notAsked)
                    && row?.eventStates["dark_mode_get"] == .allowed
            })
        let askCalls = platform.recorded.permissionCalls.filter { $0.1 }
        #expect(askCalls.count == 1 && askCalls[0].0.eventID == AEEventID(kAEGetData))

        platform.permissionStatuses.withLock { $0[AEEventID(kAESetData)] = 0 }
        model.allow(targetID: AutomationTarget.systemEventsID)
        #expect(
            await eventually {
                model.rows.first { $0.id == AutomationTarget.systemEventsID }?.phase == .resolved(.allowed)
            })
        let askCallsAfter = platform.recorded.permissionCalls.filter { $0.1 }
        #expect(askCallsAfter.count == 2 && askCallsAfter[1].0.eventID == AEEventID(kAESetData))
    }

    @Test func allowOnAStoppedSystemEventsStartsItFirst() async {
        let platform = FakePlatform()
        platform.runningBundles.withLock { $0 = ["com.apple.finder"] }
        platform.permissionStatuses.withLock {
            $0[LiveSystemRunner.finderTrash.eventID] = 0
            $0[AEEventID(kAEGetData)] = 0
            $0[AEEventID(kAESetData)] = 0
            $0[AEEventID(kAEOpenDocuments)] = 0
        }
        let scheduler = ManualScheduler()
        let model = AppActionsSettingsModel(
            listedCommands: { self.listedCommands() },
            reader: ConsentReader(platform: platform, scheduler: scheduler, log: RecordingLogSink()),
            channel: AppleEventChannel(platform: platform, scheduler: scheduler),
            prompts: nil, panes: knownPanes)
        model.onAppear()
        #expect(
            await eventually {
                model.rows.first { $0.id == AutomationTarget.systemEventsID }?.phase == .resolved(.notRunning)
            })
        model.allow(targetID: AutomationTarget.systemEventsID)
        #expect(
            await eventually {
                model.rows.first { $0.id == AutomationTarget.systemEventsID }?.phase == .resolved(.allowed)
            })
        #expect(platform.recorded.startedHidden == ["com.apple.systemevents"])
    }

    @Test func pageIdentifiersKeepTheirNames() {
        #expect(SettingsPage.general.axName == "general")
        #expect(SettingsPage.commands.axName == "commands")
        #expect(SettingsPage.windowManagement.axName == "window-management")
        #expect(SettingsPage.appActions.axName == "app-actions")
        #expect(SettingsPage.advanced.axName == "advanced")
    }

    @Test func theAccessibilityRowFollowsThePrompts() {
        let access = FakeAccess(granted: false)
        var opened: [URL] = []
        let prompts = PermissionPrompts(
            access: access, gate: PostEventGate(access: access), panes: knownPanes,
            openURL: { opened.append($0) })
        let platform = FakePlatform()
        let scheduler = ManualScheduler()
        let model = AppActionsSettingsModel(
            listedCommands: { self.listedCommands() },
            reader: ConsentReader(platform: platform, scheduler: scheduler, log: RecordingLogSink()),
            channel: AppleEventChannel(platform: platform, scheduler: scheduler),
            prompts: prompts, panes: knownPanes)
        #expect(model.showsAccessibilityRow)
        #expect(!model.isAccessibilityGranted)
        #expect(model.allowAccessibility() == .promptedListen)
        #expect(model.allowAccessibility() == .openedPane)
        #expect(opened == [knownPanes.accessibilityURL])
    }

    @Test func theWelcomeListsAppActionsAndReadsNothing() {
        let access = FakeAccess(granted: false)
        let prompts = PermissionPrompts(access: access, gate: PostEventGate(access: access), panes: knownPanes)
        let welcome = WelcomeModel(
            prompts: prompts, clipboard: FakeClipboard(), privacy: PasteboardPrivacy(),
            ownWrites: nil, probe: nil)
        #expect(WelcomeModel.appActionsText.contains("Settings > App Actions"))
        #expect(WelcomeModel.intro.contains("find your files"))
        welcome.refresh()
        welcome.done()
    }

    @Test func aRefusedSendOpensTheSheetAndUpdatesMenuAndStatus() throws {
        let finder = try #require(AutomationTarget.byID(AutomationTarget.finderID))
        var opened: [URL] = []
        let presenter = AutomationDeniedPresenter(
            panes: knownPanes, openURL: { opened.append($0) },
            makeWindow: {
                let host = HostedWindowController(
                    spec: HostedWindowSpec(
                        title: "Flash", identifier: "flash.automation.denied",
                        size: NSSize(width: SettingsMetrics.onboardingWidth, height: SettingsMetrics.onboardingHeight),
                        autosaveName: nil),
                    activator: FakeActivator(), scheduler: ManualScheduler(), probe: nil, registry: HostedWindows())
                host.orderFront = { _ in }
                return host
            })
        presenter.show(target: finder, commandTitle: "Empty Trash")
        #expect(presenter.isVisible)
        #expect(presenter.model?.title == "Flash may not control Finder")
        presenter.model?.openSystemSettings()
        #expect(opened == [knownPanes.automationURL])
        presenter.model?.notNow()
        #expect(!presenter.isVisible)

        let appModel = AppModel()
        let deniedText = AutomationText.deniedStatus(target: finder, panes: knownPanes)
        appModel.actionFinished(deniedText, kind: .automationDenied)
        #expect(appModel.statusLine == deniedText)
        #expect(appModel.menuItems.contains(.automation(deniedText)))

        // A more serious status line hides the menu button.
        appModel.startError = "Failed"
        #expect(!appModel.menuItems.contains(.automation(deniedText)))
        appModel.startError = nil
        #expect(appModel.menuItems.contains(.automation(deniedText)))

        // A system command success clears the automationDenied line.
        appModel.actionFinished(nil, kind: .system)
        #expect(appModel.statusLine == nil)
        #expect(!appModel.menuItems.contains(.automation(deniedText)))
    }

    @Test func allowOnStoppedSystemEventsReportsDidNotStartWhenLaunchOrAskFails() async {
        // Case 1: startHidden returns false.
        let platform1 = FakePlatform()
        platform1.runningBundles.withLock { $0 = ["com.apple.finder"] }
        platform1.startHiddenSucceeds.withLock { $0 = false }
        let scheduler1 = ManualScheduler()
        let model1 = AppActionsSettingsModel(
            listedCommands: { self.listedCommands() },
            reader: ConsentReader(platform: platform1, scheduler: scheduler1, log: RecordingLogSink()),
            channel: AppleEventChannel(platform: platform1, scheduler: scheduler1),
            prompts: nil, panes: knownPanes)
        model1.onAppear()
        #expect(
            await eventually {
                model1.rows.first { $0.id == AutomationTarget.systemEventsID }?.phase == .resolved(.notRunning)
            })
        model1.allow(targetID: AutomationTarget.systemEventsID)
        #expect(
            await eventually {
                model1.rows.first { $0.id == AutomationTarget.systemEventsID }?.phase == .didNotStart
            })
        #expect(
            model1.rows.first { $0.id == AutomationTarget.systemEventsID }?.stateText == AutomationText.didNotStart)

        // Case 2: startHidden succeeds, but the first ask returns -600 or -609.
        for code in [Int32(procNotFound), Int32(connectionInvalid)] {
            let platform = FakePlatform()
            platform.runningBundles.withLock { $0 = ["com.apple.finder"] }
            platform.permissionStatuses.withLock {
                $0[LiveSystemRunner.finderTrash.eventID] = 0
                $0[AEEventID(kAEGetData)] = code
                $0[AEEventID(kAESetData)] = 0
                $0[AEEventID(kAEOpenDocuments)] = 0
            }
            let scheduler = ManualScheduler()
            let model = AppActionsSettingsModel(
                listedCommands: { self.listedCommands() },
                reader: ConsentReader(platform: platform, scheduler: scheduler, log: RecordingLogSink()),
                channel: AppleEventChannel(platform: platform, scheduler: scheduler),
                prompts: nil, panes: knownPanes)
            model.onAppear()
            #expect(
                await eventually {
                    model.rows.first { $0.id == AutomationTarget.finderID }?.phase != .checking
                        && model.rows.first { $0.id == AutomationTarget.systemEventsID }?.phase
                            == .resolved(.notRunning)
                })
            model.allow(targetID: AutomationTarget.systemEventsID)
            #expect(
                await eventually {
                    model.rows.first { $0.id == AutomationTarget.systemEventsID }?.phase == .didNotStart
                })
            #expect(
                model.rows.first { $0.id == AutomationTarget.systemEventsID }?.stateText
                    == AutomationText.didNotStart)
            // Must return early without reading the remaining feature (kAESetData).
            let systemEventsCalls = platform.recorded.permissionCalls.filter {
                $0.0.target == .bundle("com.apple.systemevents")
            }
            #expect(systemEventsCalls.count == 1 && systemEventsCalls[0].0.eventID == AEEventID(kAEGetData))
        }
    }

    @Test func settingsModelDetachStopsAppActionsObserver() async {
        let platform = FakePlatform()
        platform.permissionStatuses.withLock {
            $0[LiveSystemRunner.finderTrash.eventID] = 0
            $0[AEEventID(kAEGetData)] = 0
            $0[AEEventID(kAESetData)] = 0
            $0[AEEventID(kAEOpenDocuments)] = 0
        }
        let center = NotificationCenter()
        let scheduler = ManualScheduler()
        let appActions = AppActionsSettingsModel(
            listedCommands: { self.listedCommands() },
            reader: ConsentReader(platform: platform, scheduler: scheduler, log: RecordingLogSink()),
            channel: AppleEventChannel(platform: platform, scheduler: scheduler),
            prompts: nil, panes: knownPanes, notificationCenter: center)
        let settings = SettingsModel(
            core: FakeCore(), loginItem: FakeLoginItem(), store: MemoryStore(), recorder: nil)
        settings.appActions = appActions

        appActions.onAppear()
        #expect(await eventually { appActions.rows.allSatisfy { $0.phase == .resolved(.allowed) } })
        let callsBeforeDetach = platform.recorded.permissionCalls.count

        settings.detach()
        center.post(name: NSApplication.didBecomeActiveNotification, object: nil)
        #expect(platform.recorded.permissionCalls.count == callsBeforeDetach)
    }
}
