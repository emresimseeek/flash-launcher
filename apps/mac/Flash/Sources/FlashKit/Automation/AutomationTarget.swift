import AppKit
import Carbon
import CoreServices
import Foundation

/// Where an Apple event goes.
public enum AppleEventTarget: Hashable, Sendable {
    case bundle(String)
    /// Captured frontmost browser bundle identifier (empty on the stateless Settings > App Actions row).
    case frontApp(String)
    /// loginwindow, as `{0, kSystemProcess}`: Apple's Process Manager constant for the system
    /// process that handles Restart, Shut Down and Log Out events.
    case systemProcess

    /// The bundle identifier if this target addresses an application by bundle ID.
    public var bundleID: String? {
        switch self {
        case .bundle(let id): return id
        case .frontApp(let id): return id.isEmpty ? nil : id
        case .systemProcess: return nil
        }
    }
}

/// Root container of an Apple event object specifier.
public enum SpecifierRoot: Hashable, Sendable {
    /// The target application itself (`typeNull` container).
    case application
    /// A file URL container (`typeFileURL`).
    case fileURL(URL)
}

/// Unique identifier for an Apple event element specifier (`formUniqueID` / `'ID  '`).
public enum SpecifierID: Hashable, Sendable {
    case text(String)
    case integer(Int32)
}

/// Target element selection inside an Apple event object specifier step.
public enum ElementTarget: Hashable, Sendable {
    /// 1-based position (`formAbsolutePosition` / `'indx'`).
    case index(Int32)
    /// Every element (`formAbsolutePosition` with `kAEAll` `typeAbsoluteOrdinal`).
    case all
    /// Element matched by unique identifier (`formUniqueID` / `'ID  '`).
    case id(SpecifierID)
}

/// One step inside an Apple event object specifier, ordered from the root container outward.
public enum SpecifierStep: Hashable, Sendable {
    /// A property specifier (`cProperty`, `formPropertyID`).
    case property(FourCharCode)
    /// An element specifier (`indx`, `all `, or `ID  `).
    case element(FourCharCode, ElementTarget)

    /// An indexed element specifier (`formAbsolutePosition` / `'indx'`, 1-based).
    public static func element(_ classCode: FourCharCode, index: Int32) -> SpecifierStep {
        .element(classCode, .index(index))
    }

    /// An element specifier matched by unique identifier (`formUniqueID` / `'ID  '`).
    public static func element(_ classCode: FourCharCode, id: SpecifierID) -> SpecifierStep {
        .element(classCode, .id(id))
    }

    /// An element specifier selecting every element (`formAbsolutePosition`, `kAEAll`).
    public static func everyElement(_ classCode: FourCharCode) -> SpecifierStep {
        .element(classCode, .all)
    }

    /// An element specifier matched by string unique identifier (`formUniqueID` / `'ID  '`).
    public static func element(_ classCode: FourCharCode, id: String) -> SpecifierStep {
        .element(classCode, .id(.text(id)))
    }
}

/// A full Apple event object specifier chain.
public struct SpecifierPath: Hashable, Sendable {
    public var root: SpecifierRoot
    public var steps: [SpecifierStep]

    public init(root: SpecifierRoot = .application, steps: [SpecifierStep]) {
        self.root = root
        self.steps = steps
    }
}

/// A typed descriptor value used for direct objects and named parameters.
public enum AppleEventValue: Hashable, Sendable {
    case specifier(SpecifierPath)
    case specifiers([SpecifierPath])
    case text(String)
    case integer(Int32)
    case double(Double)
    case boolean(Bool)
    case typeCode(OSType)
    case record([FourCharCode: AppleEventValue])
}

/// Element coercion kind requested inside a strict `AppleEventExpectedReply.listOf` reply.
public enum AppleEventListElementKind: Hashable, Sendable {
    case text
    case date
    case boolean
}

/// Decoded item inside a `typeAEList` reply direct object.
public enum AppleEventReplyValue: Equatable, Sendable {
    case text(String)
    case integer(Int32)
    case date(Date)
    case boolean(Bool)
    case missing
    case list([AppleEventReplyValue])
}

/// What reply direct-object shape a request expects to decode.
public enum AppleEventExpectedReply: Hashable, Sendable {
    case none
    case boolean
    case text
    case texts
    case list
    case listOf(AppleEventListElementKind)
    case specifier
    case fileURLs
    case enumCode
    case double
}

/// Which serial queue sends an Apple event.
public enum AppleEventQueue: Hashable, Sendable {
    /// Commands that mutate or control apps (Empty Trash, Dark Mode, Show Info).
    case system
    /// Object reads (Finder Selection, etc.) isolated so a consent dialog never stalls system commands.
    case appObjects
    /// Serialized lane for Apple Notes reads and mutations.
    case notes
}

/// One Apple event to send or check consent for.
public struct AppleEventRequest: Hashable, Sendable {
    public var eventClass: AEEventClass
    public var eventID: AEEventID
    public var target: AppleEventTarget
    /// True: wait for the reply and allow interaction, which is what shows the Automation prompt
    /// on first use. False: send without a reply.
    public var waitsForReply: Bool
    /// Optional direct object (`keyDirectObject`).
    public var directObject: AppleEventValue?
    /// Additional named parameters keyed by four-char `AEKeyword` (for example `keyAEData`).
    public var parameters: [FourCharCode: AppleEventValue]
    /// Optional `keyAERequestedType` (`'rtyp'`) type code.
    public var requestedType: FourCharCode?
    /// Expected direct-object reply decoding.
    public var expectedReply: AppleEventExpectedReply
    /// Serial queue on which the event is sent.
    public var queue: AppleEventQueue
    /// Optional per-request reply timeout in seconds (defaults to `MacAppleEventPlatform.appleEventTimeoutSeconds`).
    public var timeoutSeconds: TimeInterval?

    public init(
        eventClass: AEEventClass,
        eventID: AEEventID,
        target: AppleEventTarget,
        waitsForReply: Bool,
        directObject: AppleEventValue? = nil,
        parameters: [FourCharCode: AppleEventValue] = [:],
        requestedType: FourCharCode? = nil,
        expectedReply: AppleEventExpectedReply = .none,
        queue: AppleEventQueue = .system,
        timeoutSeconds: TimeInterval? = nil
    ) {
        self.eventClass = eventClass
        self.eventID = eventID
        self.target = target
        self.waitsForReply = waitsForReply
        self.directObject = directObject
        self.parameters = parameters
        self.requestedType = requestedType
        self.expectedReply = expectedReply
        self.queue = queue
        self.timeoutSeconds = timeoutSeconds
    }
}

/// The status and optional decoded direct object returned by sending an Apple event.
public struct AppleEventReply: Equatable, Sendable {
    public var status: Int32
    /// Populated when `expectedReply == .boolean` and the reply coerces to `typeBoolean`.
    public var boolean: Bool?
    /// Populated when `expectedReply == .text`.
    public var text: String?
    /// Populated when `expectedReply == .texts` (a single text counts as a list of one).
    public var texts: [String]?
    /// Populated when `expectedReply == .list` or `.listOf`.
    public var list: [AppleEventReplyValue]?
    /// Populated when `expectedReply == .specifier`.
    public var specifier: SpecifierPath?
    /// Populated when `expectedReply == .fileURLs` (coerced via `fileURLValue`).
    public var fileURLs: [URL]?
    /// Populated when `expectedReply == .enumCode` and `enumCodeValue != 0`.
    public var enumCode: OSType?
    /// Populated when `expectedReply == .double` and the reply coerces to `typeIEEE64BitFloatingPoint`.
    public var doubleValue: Double?

    public init(
        status: Int32,
        boolean: Bool? = nil,
        text: String? = nil,
        texts: [String]? = nil,
        list: [AppleEventReplyValue]? = nil,
        specifier: SpecifierPath? = nil,
        fileURLs: [URL]? = nil,
        enumCode: OSType? = nil,
        doubleValue: Double? = nil
    ) {
        self.status = status
        self.boolean = boolean
        self.text = text
        self.texts = texts
        self.list = list
        self.specifier = specifier
        self.fileURLs = fileURLs
        self.enumCode = enumCode
        self.doubleValue = doubleValue
    }
}

/// OS seam for Apple events, Automation consent queries and hidden launch of background targets.
public protocol AppleEventPlatform: AnyObject, Sendable {
    /// Sends `request` and returns its OSStatus (or NSError code) and decoded reply.
    func send(_ request: AppleEventRequest) -> AppleEventReply
    /// Checks Automation permission for `request`. Must be called off the main thread.
    func automationPermission(_ request: AppleEventRequest, askUserIfNeeded: Bool) -> Int32
    /// Whether at least one process with `bundleID` is currently running.
    func isRunning(bundleID: String) -> Bool
    /// Launches `bundleID` without activating it; `done` receives whether a running app came back.
    func startHidden(
        bundleID: String, hides: Bool, addsToRecentItems: Bool, done: @escaping @MainActor (Bool) -> Void
    )
}

/// Queue routing policy for an Automation target.
public enum AutomationSendLane: Equatable, Sendable {
    case system
    case own
}

/// One command-to-event mapping inside an `AutomationTarget`.
public struct AutomationFeature: Equatable, Sendable {
    /// Core command stable id (without the `commands:` prefix), e.g. `system.empty_trash`,
    /// or a row-action key for entries that are not commands.
    public var commandID: String
    /// Short name used in timing-mode lines (e.g. `finder`, `restart`, `dark_mode`).
    public var eventName: String
    /// Whether this event appears in the launch-time `automation ...` probe line.
    public var inProbeLine: Bool
    /// The Apple event sent for this feature.
    public var request: AppleEventRequest

    public init(commandID: String, eventName: String, inProbeLine: Bool = true, request: AppleEventRequest) {
        self.commandID = commandID
        self.eventName = eventName
        self.inProbeLine = inProbeLine
        self.request = request
    }
}

/// One target application or system process that Flash controls through Apple events.
public struct AutomationTarget: Equatable, Identifiable, Sendable {
    public var id: String
    public var address: AppleEventTarget
    public var shownName: String
    public var features: [AutomationFeature]
    /// True only for background agent apps (`LSUIElement` / `LSBackgroundOnly`) that Flash may
    /// launch hidden without putting a window on screen.
    public var startsWithoutWindow: Bool
    /// False when macOS does not gate the target behind Automation consent, so there is nothing
    /// for the user to toggle in Settings > App Actions.
    public var isListed: Bool
    /// True for loginwindow power commands, whose UI copy uses power-command wording instead of
    /// an application name.
    public var isSystemPower: Bool
    /// When non-nil, this target has no fixed address (for example Browsers); Settings > App
    /// Actions lists it with no consent state and displays this note instead.
    public var statelessNote: String? = nil
    /// True for windowed apps (Notes) that Flash starts hidden on explicit user action.
    public var startsHiddenOnRequest: Bool = false
    /// Queue lane used when sending to this target.
    public var sendLane: AutomationSendLane = .system

    public var canStartHidden: Bool { startsWithoutWindow || startsHiddenOnRequest }
    public var hidesWhenStarted: Bool { !startsWithoutWindow && startsHiddenOnRequest }
    public var addsToRecentItemsOnStart: Bool { !hidesWhenStarted }

    public static let finderID = "finder"
    public static let loginwindowID = "loginwindow"
    public static let systemEventsID = "system_events"
    public static let browsersID = "browsers"
    public static let safariID = "safari"
    public static let chromeID = "chrome"
    public static let tabBrowserIDs: Set<String> = [safariID, chromeID]
    public static let musicID = "music"
    public static let spotifyID = "spotify"
    public static let notesID = "notes"

    /// The single target table shared by `LiveSystemRunner`, object readers, the launch probe,
    /// and Settings > App Actions.
    public static let all: [AutomationTarget] = [
        AutomationTarget(
            id: finderID,
            address: .bundle("com.apple.finder"),
            shownName: "Finder",
            features: [
                AutomationFeature(
                    commandID: "system.empty_trash",
                    eventName: "finder",
                    request: AppleEventRequest(
                        eventClass: AEEventClass(fourCharCode("fndr")),
                        eventID: AEEventID(fourCharCode("empt")),
                        target: .bundle("com.apple.finder"),
                        waitsForReply: true)),
                AutomationFeature(
                    commandID: "files.selection",
                    eventName: "finder_selection",
                    inProbeLine: false,
                    request: AppleEventRequest(
                        eventClass: AEEventClass(kAECoreSuite),
                        eventID: AEEventID(kAEGetData),
                        target: .bundle("com.apple.finder"),
                        waitsForReply: true,
                        directObject: .specifier(
                            SpecifierPath(
                                root: .application,
                                steps: [.property(fourCharCode("sele")), .property(fourCharCode("pURL"))])),
                        expectedReply: .texts,
                        queue: .appObjects)),
                AutomationFeature(
                    commandID: "row_action.show_info",
                    eventName: "finder_show_info",
                    inProbeLine: false,
                    request: AppleEventRequest(
                        eventClass: AEEventClass(kCoreEventClass),
                        eventID: AEEventID(kAEOpenDocuments),
                        target: .bundle("com.apple.finder"),
                        waitsForReply: true)),
            ],
            startsWithoutWindow: false,
            isListed: true,
            isSystemPower: false),
        AutomationTarget(
            id: loginwindowID,
            address: .systemProcess,
            shownName: "the system",
            features: [
                AutomationFeature(
                    commandID: "system.restart",
                    eventName: "restart",
                    request: AppleEventRequest(
                        eventClass: AEEventClass(kCoreEventClass),
                        eventID: AEEventID(kAERestart),
                        target: .systemProcess,
                        waitsForReply: false)),
                AutomationFeature(
                    commandID: "system.shut_down",
                    eventName: "shut_down",
                    request: AppleEventRequest(
                        eventClass: AEEventClass(kCoreEventClass),
                        eventID: AEEventID(kAEShutDown),
                        target: .systemProcess,
                        waitsForReply: false)),
                AutomationFeature(
                    commandID: "system.log_out",
                    eventName: "log_out",
                    request: AppleEventRequest(
                        eventClass: AEEventClass(kCoreEventClass),
                        eventID: AEEventID(kAEReallyLogOut),
                        target: .systemProcess,
                        waitsForReply: false)),
            ],
            startsWithoutWindow: false,
            // Measured on a hardened macOS 27.2 build: loginwindow power events return -1744
            // (errAEEventWouldRequireUserConsent), so they are gated by Automation consent.
            isListed: true,
            isSystemPower: true),
        AutomationTarget(
            id: systemEventsID,
            address: .bundle("com.apple.systemevents"),
            shownName: "System Events",
            features: [
                AutomationFeature(
                    commandID: "system.toggle_dark_mode",
                    eventName: "dark_mode_get",
                    inProbeLine: false,
                    request: AppleEventRequest(
                        eventClass: AEEventClass(kAECoreSuite),
                        eventID: AEEventID(kAEGetData),
                        target: .bundle("com.apple.systemevents"),
                        waitsForReply: true,
                        directObject: .specifier(
                            SpecifierPath(
                                root: .application,
                                steps: [.property(fourCharCode("aprp")), .property(fourCharCode("thme"))])),
                        expectedReply: .boolean)),
                AutomationFeature(
                    commandID: "system.toggle_dark_mode",
                    eventName: "dark_mode",
                    inProbeLine: true,
                    request: AppleEventRequest(
                        eventClass: AEEventClass(kAECoreSuite),
                        eventID: AEEventID(kAESetData),
                        target: .bundle("com.apple.systemevents"),
                        waitsForReply: true,
                        directObject: .specifier(
                            SpecifierPath(
                                root: .application,
                                steps: [.property(fourCharCode("aprp")), .property(fourCharCode("thme"))])))),
            ],
            startsWithoutWindow: true,
            isListed: true,
            isSystemPower: false),
        AutomationTarget(
            id: browsersID,
            address: .frontApp(""),
            shownName: "Browsers",
            features: [
                AutomationFeature(
                    commandID: "browser.current_tab",
                    eventName: "browser_current_tab",
                    inProbeLine: false,
                    request: AppleEventRequest(
                        eventClass: AEEventClass(kAECoreSuite),
                        eventID: AEEventID(kAEGetData),
                        target: .frontApp(""),
                        waitsForReply: true,
                        expectedReply: .text,
                        queue: .appObjects)),
                AutomationFeature(
                    commandID: "row_action.add_to_reading_list",
                    eventName: "safari_reading_list",
                    inProbeLine: false,
                    request: AppleEventRequest(
                        eventClass: AEEventClass(fourCharCode("sfri")),
                        eventID: AEEventID(fourCharCode("arli")),
                        target: .frontApp(""),
                        waitsForReply: true)),
            ],
            startsWithoutWindow: false,
            isListed: true,
            isSystemPower: false,
            statelessNote: "macOS asks once per browser"),
        AutomationTarget(
            id: safariID,
            address: .bundle("com.apple.Safari"),
            shownName: "Safari",
            features: [
                AutomationFeature(
                    commandID: "browsers.tabs",
                    eventName: "safari_tabs",
                    inProbeLine: false,
                    request: BrowserTabsReader.consentRequest(bundleID: "com.apple.Safari"))
            ],
            startsWithoutWindow: false,
            isListed: true,
            isSystemPower: false),
        AutomationTarget(
            id: chromeID,
            address: .bundle("com.google.Chrome"),
            shownName: "Google Chrome",
            features: [
                AutomationFeature(
                    commandID: "browsers.tabs",
                    eventName: "chrome_tabs",
                    inProbeLine: false,
                    request: BrowserTabsReader.consentRequest(bundleID: "com.google.Chrome"))
            ],
            startsWithoutWindow: false,
            isListed: true,
            isSystemPower: false),
        AutomationTarget(
            id: musicID,
            address: .bundle(AppleMusicPlayer.bundleIdentifier),
            shownName: AppleMusicPlayer.displayName,
            features: [
                AutomationFeature(
                    commandID: "media.now_playing",
                    eventName: "music_now_playing",
                    inProbeLine: false,
                    request: AppleMusicPlayer.stateRequest()),
                AutomationFeature(
                    commandID: "media.now_playing",
                    eventName: "music_play_pause",
                    inProbeLine: false,
                    request: PlayerActionPerformer.togglePlaybackRequest(token: AppleMusicPlayer.playerToken)!),
                AutomationFeature(
                    commandID: "media.now_playing",
                    eventName: "music_next",
                    inProbeLine: false,
                    request: PlayerActionPerformer.nextTrackRequest(token: AppleMusicPlayer.playerToken)!),
                AutomationFeature(
                    commandID: "media.now_playing",
                    eventName: "music_previous",
                    inProbeLine: false,
                    request: PlayerActionPerformer.previousTrackRequest(token: AppleMusicPlayer.playerToken)!),
                AutomationFeature(
                    commandID: "media.now_playing",
                    eventName: "music_favorite",
                    inProbeLine: false,
                    request: PlayerActionPerformer.favoriteRequest(favorited: true)),
                AutomationFeature(
                    commandID: "media.now_playing",
                    eventName: "music_reveal",
                    inProbeLine: false,
                    request: PlayerActionPerformer.revealMusicRequest()),
            ],
            startsWithoutWindow: false,
            isListed: true,
            isSystemPower: false),
        AutomationTarget(
            id: spotifyID,
            address: .bundle(SpotifyPlayer.bundleIdentifier),
            shownName: SpotifyPlayer.displayName,
            features: [
                AutomationFeature(
                    commandID: "media.now_playing",
                    eventName: "spotify_now_playing",
                    inProbeLine: false,
                    request: SpotifyPlayer.stateRequest()),
                AutomationFeature(
                    commandID: "media.now_playing",
                    eventName: "spotify_play_pause",
                    inProbeLine: false,
                    request: PlayerActionPerformer.togglePlaybackRequest(token: SpotifyPlayer.playerToken)!),
                AutomationFeature(
                    commandID: "media.now_playing",
                    eventName: "spotify_next",
                    inProbeLine: false,
                    request: PlayerActionPerformer.nextTrackRequest(token: SpotifyPlayer.playerToken)!),
                AutomationFeature(
                    commandID: "media.now_playing",
                    eventName: "spotify_previous",
                    inProbeLine: false,
                    request: PlayerActionPerformer.previousTrackRequest(token: SpotifyPlayer.playerToken)!),
            ],
            startsWithoutWindow: false,
            isListed: true,
            isSystemPower: false),
        AutomationTarget(
            id: notesID,
            address: .bundle("com.apple.Notes"),
            shownName: "Notes",
            features: [
                AutomationFeature(
                    commandID: "app_notes.search",
                    eventName: "notes_read",
                    inProbeLine: false,
                    request: AppleEventRequest(
                        eventClass: AEEventClass(kAECoreSuite),
                        eventID: AEEventID(kAEGetData),
                        target: .bundle("com.apple.Notes"),
                        waitsForReply: true,
                        directObject: .specifier(
                            SpecifierPath(steps: [
                                .property(fourCharCode("dfac")),
                                .property(fourCharCode("dfol")),
                                .property(fourCharCode("pnam")),
                            ])),
                        expectedReply: .text,
                        queue: .notes)),
                AutomationFeature(
                    commandID: "app_notes.create",
                    eventName: "notes_create",
                    inProbeLine: false,
                    request: AppleEventRequest(
                        eventClass: AEEventClass(kAECoreSuite),
                        eventID: AEEventID(kAECreateElement),
                        target: .bundle("com.apple.Notes"),
                        waitsForReply: true,
                        queue: .notes)),
            ],
            startsWithoutWindow: false,
            isListed: true,
            isSystemPower: false,
            startsHiddenOnRequest: true,
            sendLane: .own),
    ]

    public static func byID(_ id: String) -> AutomationTarget? {
        all.first { $0.id == id }
    }

    public static func feature(commandID: String) -> (target: AutomationTarget, feature: AutomationFeature)? {
        for target in all {
            if let feature = target.features.first(where: { $0.commandID == commandID }) {
                return (target, feature)
            }
        }
        return nil
    }

    public static var probeFeatures: [AutomationFeature] {
        all.flatMap { $0.features.filter(\.inProbeLine) }
    }
}
