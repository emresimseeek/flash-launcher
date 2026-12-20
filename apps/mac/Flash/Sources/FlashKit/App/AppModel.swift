import FlashCore
import Foundation
import Observation

/// The user-facing texts of the error states. "Flash" is capitalised wherever a user sees the name.
public enum StatusText {
    public static func coreFailed(_ error: FlashError, dataFolder: String) -> String {
        switch error.kind {
        case .databaseTooNew:
            return "Flash could not start: flash.db was written by a newer Flash; it was left untouched"
        case .io:
            return "Flash could not start: the data folder \(dataFolder) is not writable"
        default:
            return "Flash could not start: \(error.message)"
        }
    }

    public static let versionMismatch = "Flash and its core do not match; reinstall Flash"
    public static let appCouldNotOpen = "That app could not be opened"
    public static let appGone = "That app is no longer there"
    public static let noResults = "No results"
    public static let shortcutItemGone = "That shortcut's item is gone"

    public static func shortcutsNotRegistered(_ count: Int) -> String {
        count == 1 ? "1 shortcut could not be registered" : "\(count) shortcuts could not be registered"
    }

    public static func backgroundError(_ error: FlashError) -> String {
        "Flash had a problem: \(error.message)"
    }

    public static let expandOff = "Snippet expansion is off"
    public static let snippetsNeedPermission = "Snippets: needs permission"
    public static let snippetsSecurePaused = "Snippets paused: secure input is on"
    public static let longSnippetsNeedClipboard = "Long snippets need clipboard access: Flash > Settings > Snippets"
    public static let clipboardPaused = "Clipboard history is paused: macOS asks before Flash may read the clipboard"
    public static let clipboardOff = "Clipboard history is off: Flash may not read the clipboard"
    public static let clipboardRelaunch = "Quit and reopen Flash to turn clipboard history on"
    public static let watchersOff = "Watchers off (test mode)"

    /// The menu's snippet line for `status`; nil where everything works or nothing is set up.
    public static func snippetLine(_ status: SnippetStatus) -> String? {
        switch status {
        case .off: return expandOff
        case .needsPermission: return snippetsNeedPermission
        case .securePaused: return snippetsSecurePaused
        case .watchersOff: return watchersOff
        case .expanding, .noSnippets: return nil
        }
    }

    /// The menu's clipboard line for `state`.
    public static func clipboardLine(_ state: PasteboardAccessState) -> String? {
        switch state {
        case .countsOnly: return clipboardPaused
        case .stopped: return clipboardOff
        case .relaunchNeeded: return clipboardRelaunch
        case .recording, .watchersOff: return nil
        }
    }
}

/// One item of the menu bar menu.
public enum MenuItem: Equatable, Sendable {
    /// "Open Flash" with the hotkey as text.
    case open(title: String)
    /// The checkable "Expand Snippets" switch.
    case expandSnippets(on: Bool)
    /// Reopens the first-launch welcome window.
    case welcome
    /// A snippet status that opens the permission sheet when clicked.
    case permission(String)
    /// The files access line; a click opens Settings > Files.
    case filesAccess(String)
    /// An Automation refusal status line; a click opens Settings > App Actions.
    case automation(String)
    /// Shown while a two-factor recovery is waiting or due; opens Settings > Account.
    case accountAttention
    case settings
    /// Local plugin management submenu, shown only while `core.developer_mode` is on.
    case localPlugins([InstalledPlugin])
    /// What is wrong, shown as a disabled line.
    case status(String)
    /// A hint that needs no fix from Flash, shown as a disabled line below the status.
    case note(String)
    case openLogFolder
    case quit

    public var title: String {
        switch self {
        case .open(let title): return title
        case .expandSnippets: return "Expand Snippets"
        case .welcome: return "Welcome to Flash…"
        case .accountAttention: return "Account needs attention…"
        case .settings: return "Settings…"
        case .localPlugins: return "Local Plugins"
        case .status(let text), .note(let text), .permission(let text), .filesAccess(let text), .automation(let text):
            return text
        case .openLogFolder: return "Open Log Folder"
        case .quit: return "Quit Flash"
        }
    }
}

/// Active timer summary shown in the menu bar popover.
public struct MenuTimerSnapshot: Equatable, Sendable {
    public let id: UInt64
    public let title: String
    public let remainingText: String
    public let isRunning: Bool
    public let primaryVerb: String

    public init(id: UInt64, title: String, remainingText: String, isRunning: Bool, primaryVerb: String) {
        self.id = id
        self.title = title
        self.remainingText = remainingText
        self.isRunning = isRunning
        self.primaryVerb = primaryVerb
    }
}

/// Optional shortcut labels displayed beside quick commands in the menu bar popover.
public struct MenuShortcutHints: Equatable, Sendable {
    public var clipboard: String?
    public var files: String?
    public var quicklinks: String?

    public init(clipboard: String? = nil, files: String? = nil, quicklinks: String? = nil) {
        self.clipboard = clipboard
        self.files = files
        self.quicklinks = quicklinks
    }
}

/// The state the menu bar item shows. Observable, so the SwiftUI menu follows it.
@MainActor
@Observable
public final class AppModel {
    /// Status bar visibility: false when the user removed the item; Flash keeps running and the
    /// hotkey still works.
    public var isMenuBarInserted = true {
        didSet {
            if oldValue != isMenuBarInserted { onMenuBarInsertedChanged?(isMenuBarInserted) }
            if oldValue, !isMenuBarInserted { onMenuBarRemoved?() }
        }
    }
    @ObservationIgnored public var onMenuBarRemoved: (@MainActor () -> Void)?
    @ObservationIgnored public var onMenuBarInsertedChanged: (@MainActor (Bool) -> Void)?
    /// Core failed to start, or the ABI does not match: the panel can show nothing else.
    public var startError: String?
    /// Structured kind for `startError` when the failure came from the core bridge.
    public var startErrorKind: FlashErrorKind?
    public var hotkeyState: HotKeyState = .idle
    /// The registered combo shown next to "Open Flash"; nil when none is registered.
    public var hotkeyDisplay: String? = (try? Combo(parsing: defaultLauncherCombo))?.display
    /// An app that could not be opened; cleared by the next successful open.
    public var openError: String?
    /// A background error from the core; kept until the next start.
    public var backgroundError: String?
    /// An installed app uses the registered combo by default: shown in the menu below the status,
    /// and once in the panel at the next show.
    public var hotkeyNote: String?
    /// The dangling-shortcut counts, for the settings window.
    public var dangling: DanglingShortcuts?
    /// A failed action (a system command, a paste, a link, a pin) until the next success of its kind.
    public var actionError: String?
    /// The kind `actionError` belongs to.
    public var actionErrorKind: ActionFailureKind?
    /// How many command hotkeys could not be registered.
    public var commandHotkeyFailures = 0
    /// `[snippets] expand`, which the menu's switch shows and writes.
    public var isExpandOn = true
    public var snippetStatus: SnippetStatus = .noSnippets
    public var pasteboardState: PasteboardAccessState = .recording
    /// A paste-mode expansion kept its keyword because the clipboard could not be put back.
    public var isPasteRefused = false
    /// At most two files lines: the index line, then the access line (`isAccessLine` is true for the access line).
    public var filesLines: [(text: String, isAccessLine: Bool)] = []
    /// `core.developer_mode`: gates the "Local Plugins" menu-bar submenu.
    public var developerMode = false
    /// Installed local plugins, as the core last reported them.
    public var installedPlugins: [InstalledPlugin] = []
    /// True while a two-factor recovery is waiting or due.
    public var accountNeedsAttention = false
    /// Active timer or pomodoro summary for the menu bar popover.
    public var activeTimer: MenuTimerSnapshot?
    /// Most recent recorded text clip for quick copy in the menu bar popover (never logged).
    public var latestClipboardText: String?
    /// Bound command shortcuts shown on quick command rows in the menu bar popover.
    public var menuShortcuts = MenuShortcutHints()
    /// Tracks which UI host (`calendarWindow` vs `launcher`) owns `native.calendar` pages/messages.
    @ObservationIgnored public let nativeCalendarRouter = NativeCalendarRouter()
    /// On-demand floating Markdown Notes & Tasks window controller; nil until wired and idle until opened.
    @ObservationIgnored public var notesWindow: NotesWindowController?
    /// Flash AI: Quick AI, Inline Quick AI, Selection Palette, and AI Chat; holds no window or stream while idle.
    @ObservationIgnored public var ai: AiController?
    @ObservationIgnored public var aiQuick: QuickAiController?
    @ObservationIgnored public var aiInlineQuick: AiInlineQuickModel?
    @ObservationIgnored public var aiSelectionPalette: AiSelectionPaletteController?
    @ObservationIgnored public var aiChat: AiChatWindowController?
    /// Flash MCP Hub controller and floating window; holds zero idle timers when closed.
    @ObservationIgnored public var mcp: McpController?
    @ObservationIgnored public var mcpHub: McpHubWindowController?
    /// Whether the Flash MCP Gateway is currently running (embedded or attached).
    public var isMcpGatewayRunning = false
    /// Concise MCP Gateway status shown in the menu bar Tools submenu.
    public var mcpGatewaySummary = "MCP Gateway \u{00B7} Stopped"
    /// Flash Sparks autonomous multi-agent workspace controller, standalone window, and opt-in HUD.
    @ObservationIgnored public var sparks: SparksController?
    @ObservationIgnored public var sparksWindow: SparksWindowController?
    @ObservationIgnored public var sparksHud: SparksPresenceHudController?
    /// Concise ambient presence summary shown in the menu bar.
    public var sparksPresenceLabel = "Sparks \u{00B7} Idle"
    public var sparksTopApprovalId: String?
    public var sparksTopApprovalTool: String?
    public var sparksPrimaryThreadId: String?
    /// Pastes Quick AI replies and Quick Fix results into the app that was in front.
    @ObservationIgnored public var aiInserter: DictationInserting?
    /// The app Quick AI was opened over, for ↩ Paste.
    @ObservationIgnored public var aiPasteTarget: String?
    /// On-demand floating pinned image overlay controller; nil until wired and idle until pinned.
    @ObservationIgnored public var pinOverlay: PinOverlayController?
    /// On-demand floating drag-and-drop File Shelf controller; nil until wired and idle until opened.
    @ObservationIgnored public var fileShelf: FileShelfController?
    /// On-demand transparent Screen Ruler overlay controller; nil until wired and idle until opened.
    @ObservationIgnored public var screenRuler: ScreenRulerController?
    /// On-demand Focus Dimmer controller; nil until wired and idle until enabled.
    @ObservationIgnored public var focusDim: FocusDimController?
    /// Whether Focus Dimmer ("Dim Inactive Windows") is currently enabled.
    public var isFocusDimEnabled = false
    /// Human-readable Focus Dimmer status (`Focus Dim · 45%` or `Off`).
    public var focusDimSummary = "Off"
    /// On-demand Menu Bar Mini System Monitor controller; nil until wired and idle until enabled.
    @ObservationIgnored public var menuBarMonitor: MenuBarMonitorController?
    /// Whether Menu Bar Mini System Monitor is currently active.
    public var isMenuBarMonitorEnabled = false
    /// Active display mode for the Menu Bar Mini System Monitor.
    public var menuBarMonitorMode: MenuBarMonitorMode = .compact
    /// On-demand Custom Snap Zones overlay controller; nil until wired and idle until opened.
    @ObservationIgnored public var snapZones: SnapZonesController?
    /// Global Mic Mute controller; nil until wired and zero idle polling.
    @ObservationIgnored public var micMute: MicMuteController?
    /// Whether the default microphone is currently muted.
    public var isMicMuted = false
    /// Native Offline Read Aloud controller; nil until wired and lazy until first speak.
    @ObservationIgnored public var readAloud: ReadAloudController?
    /// Whether Read Aloud is currently speaking or paused.
    public var isReadingAloud = false
    /// Night Warmth & Extra Dim overlay controller; nil until wired and zero windows while off.
    @ObservationIgnored public var nightDim: NightDimController?
    /// Whether Night Warmth & Extra Dim is currently active.
    public var isNightDimEnabled = false
    /// Concise Night Warmth & Extra Dim status (`Night 2700K · Dim 35%` or `Off`).
    public var nightDimSummary = "Off"
    /// Presentation Cursor Spotlight controller; nil until wired and zero timers while off.
    @ObservationIgnored public var cursorSpotlight: CursorSpotlightController?
    /// Whether Presentation Cursor Spotlight is currently active.
    public var isCursorSpotlightEnabled = false
    /// Concise Cursor Spotlight status (`Cursor Spotlight · 44pt · Champagne` or `Cursor Spotlight · Off`).
    public var cursorSpotlightSummary = "Cursor Spotlight \u{00B7} Off"
    /// Always-on-top Floating Timer & Stopwatch HUD controller; zero timers while idle or paused.
    @ObservationIgnored public var floatingTimer: FloatingTimerController?
    /// Whether the Floating Timer & Stopwatch HUD pill is currently shown.
    public var isFloatingTimerVisible = false
    /// Concise Floating Timer status (`25:00 · Focus 25m` or `00:00.0 · Stopwatch`).
    public var floatingTimerSummary = "25:00 \u{00B7} Focus 25m"
    /// Screen Color Loupe & Live WCAG 2.1 Contrast Checker controller; zero timers while hidden.
    @ObservationIgnored public var colorLoupe: ColorLoupeController?
    /// Whether the Screen Color Loupe & Contrast panel is currently visible.
    public var isColorLoupeVisible = false
    /// Concise Color Loupe status (`#F5EFE4 · 17.56:1 AAA`).
    public var colorLoupeSummary = "#F5EFE4 \u{00B7} 17.56:1 AAA"
    /// Multi-Monitor Display Inspector & Window Teleport controller; zero timers while hidden.
    @ObservationIgnored public var displayInspector: DisplayInspectorController?
    /// Whether the Display Inspector & Teleport HUD panel is currently visible.
    public var isDisplayInspectorVisible = false
    /// Concise Display Inspector summary without display names (`Display Inspector` or `2 Displays`).
    public var displayInspectorSummary = "Display Inspector"
    /// Privacy-First Keystroke & Shortcut Visualizer controller; default off, zero monitors/timers while off.
    @ObservationIgnored public var keyVisualizer: KeyVisualizerController?
    /// Whether the Privacy-First Keystroke Visualizer HUD is currently enabled.
    public var isKeyVisualizerEnabled = false
    /// Active keystroke filter mode (`shortcutsOnly` by default).
    public var keyVisualizerMode: KeyVisualizerMode = .shortcutsOnly
    /// Concise Keystroke Visualizer summary without any keystrokes or app names.
    public var keyVisualizerSummary = "Key HUD \u{00B7} Off"
    /// Calm Break & Guided Box-Breathing Multi-Monitor Curtain controller; zero timers/windows while off.
    @ObservationIgnored public var breakCurtain: BreakCurtainController?
    /// Whether the Calm Break Curtain is currently active.
    public var isBreakCurtainActive = false
    /// Concise Calm Break summary (`Calm Break · Off` or `Calm Break · 00:20`).
    public var breakCurtainSummary = "Calm Break \u{00B7} Off"
    /// Floating Webcam-Aligned Teleprompter HUD controller; zero timers while hidden or paused.
    @ObservationIgnored public var teleprompter: TeleprompterController?
    /// Whether the Floating Teleprompter HUD panel is currently visible.
    public var isTeleprompterVisible = false
    /// Concise Teleprompter summary without ever exposing script text.
    public var teleprompterSummary = "Teleprompter \u{00B7} Ready"
    /// Live Screen Annotation & Quick Drawing overlay controller; zero windows/timers while off.
    @ObservationIgnored public var screenDraw: ScreenDrawController?
    /// Quick Capture freeze-screen screenshot & annotation overlay controller; zero windows/timers while off.
    @ObservationIgnored public var quickCapture: QuickCaptureController?
    /// Whether the Live Screen Annotation overlay is currently active.
    public var isScreenDrawActive = false
    /// Concise Screen Draw summary (`Screen Draw · Off` or `Screen Draw · Arrow · Amber · 4pt · 3 strokes`).
    public var screenDrawSummary = "Screen Draw \u{00B7} Off"
    /// Offline Synthesized Ambient Focus Noise Mixer controller; zero audio engine/timers while off.
    @ObservationIgnored public var ambientNoise: AmbientNoiseController?
    /// Whether the Ambient Focus Noise mini mixer panel is currently visible.
    public var isAmbientNoiseVisible = false
    /// Whether synthesized ambient focus audio is currently playing.
    public var isAmbientNoisePlaying = false
    /// Concise Ambient Noise summary (`Ambient · Deep Focus · 45%` or `Ambient · Off`).
    public var ambientNoiseSummary = "Ambient \u{00B7} Off"
    /// Floating World Clock & Team Timezone Scrubber Strip controller; zero timers while hidden.
    @ObservationIgnored public var worldClock: WorldClockController?
    /// Whether the Floating World Clock Strip HUD is currently visible.
    public var isWorldClockVisible = false
    /// Concise World Clock summary (`World Clock · Global Remote`).
    public var worldClockSummary = "World Clock \u{00B7} Global Remote"
    /// Floating Always-on-Top Quick Checklist controller; zero panels/timers while hidden.
    @ObservationIgnored public var quickChecklist: QuickChecklistController?
    /// Whether the Floating Quick Checklist HUD is currently visible.
    public var isQuickChecklistVisible = false
    /// Concise Quick Checklist summary without task text (`Checklist` or `Checklist · 2/5`).
    public var quickChecklistSummary = "Checklist"
    /// Auto Day/Night Theme & Wallpaper Switcher controller; zero timers while disabled and zero panels while hidden.
    /// Offline dictation into the front app or a Flash Note.
    @ObservationIgnored public var dictation: DictationController?
    /// Whether a dictation is recording or transcribing now.
    public var isDictating = false
    /// The optional whisper.cpp models, shared by the engine and Settings > Dictation.
    @ObservationIgnored public var whisperModels: WhisperModelManager?
    /// The warm loopback-only whisper-server for fast local dictation; idle RAM is zero after 5 min.
    @ObservationIgnored public var whisperServer: WhisperServerManager?
    @ObservationIgnored public var autoTheme: AutoThemeController?
    /// Whether the Auto Theme control HUD is currently visible.
    public var isAutoThemeVisible = false
    /// Whether automatic day/night scheduling is currently enabled.
    public var isAutoThemeEnabled = false
    /// Concise Auto Theme summary without file paths (`Auto Theme · Off` or `Auto Theme · Solar (Istanbul)`).
    public var autoThemeSummary = "Auto Theme \u{00B7} Off"
    /// Bluetooth Audio Quick-Connect & Battery HUD controller; zero panels/scans while hidden.
    @ObservationIgnored public var bluetoothHud: BluetoothHudController?
    /// Whether the Bluetooth Audio Quick-Connect HUD is currently visible.
    public var isBluetoothHudVisible = false
    /// Concise Bluetooth HUD summary without device names (`Bluetooth HUD` or `Bluetooth · 2/4 Connected`).
    public var bluetoothHudSummary = "Bluetooth HUD"
    /// Fast Video Compressor, Trimmer & Audio Extractor controller; zero panels/sessions while idle.
    @ObservationIgnored public var videoTools: VideoToolsController?
    /// Whether the Fast Video Tools HUD is currently visible.
    public var isVideoToolsVisible = false
    /// Concise Video Tools summary without file paths (`Video Tools · Compress` or `Video Tools · 65%`).
    public var videoToolsSummary = "Video Tools \u{00B7} Compress"
    /// Battery Health, Cycle Count & Charge-Target Alert controller; zero timers/panels while off.
    @ObservationIgnored public var batteryHealth: BatteryHealthController?
    /// Whether the Battery Health HUD is currently visible.
    public var isBatteryHealthVisible = false
    /// Active charge-target reminder threshold (`.off` by default).
    public var batteryChargeTarget: BatteryChargeTarget = .off
    /// Concise Battery Health summary without serial numbers (`Battery · 84%` or `Battery · AC Power`).
    public var batteryHealthSummary = "Battery \u{00B7} AC Power"
    /// Quick Camera Mirror Pre-Meeting HUD controller; zero sessions/panels while hidden.
    @ObservationIgnored public var cameraMirror: CameraMirrorController?
    /// Whether the Quick Camera Mirror HUD is currently visible.
    public var isCameraMirrorVisible = false
    /// Whether the Camera Mirror ring-light rim illumination is enabled.
    public var isCameraMirrorRingLightOn = false
    /// Concise Camera Mirror summary without camera names (`Camera Mirror` or `Camera Mirror · Live`).
    public var cameraMirrorSummary = "Camera Mirror"
    /// Visual Window Switcher / AltTab Card Overlay controller; zero panels/timers/scans while hidden.
    @ObservationIgnored public var visualSwitcher: VisualSwitcherController?
    /// Whether the Visual Window Switcher overlay is currently visible.
    public var isVisualSwitcherVisible = false
    /// Concise Visual Window Switcher summary without app names or window titles.
    public var visualSwitcherSummary = "Window Switcher"
    /// File Locksmith native macOS HUD controller; zero panels/timers/scans while hidden.
    @ObservationIgnored public var fileLocksmith: FileLocksmithController?
    /// Whether the File Locksmith HUD panel is currently visible.
    public var isFileLocksmithVisible = false
    /// Concise File Locksmith summary without file paths or process names.
    public var fileLocksmithSummary = "File Locksmith"
    /// Audio Device Mixer & Output/Input Routing HUD controller; zero panels/listeners while hidden.
    @ObservationIgnored public var audioMixer: AudioMixerController?
    /// Whether the Audio Device Mixer HUD panel is currently visible.
    public var isAudioMixerVisible = false
    /// Concise Audio Mixer summary without device names or UIDs.
    public var audioMixerSummary = "Audio Mixer"
    /// External & Per-Display Monitor Brightness HUD controller; zero panels/dimmers at 100%.
    @ObservationIgnored public var monitorBrightness: MonitorBrightnessController?
    /// Whether the Monitor Brightness HUD panel is currently visible.
    public var isMonitorBrightnessVisible = false
    /// Whether Sync All Displays is currently active in Monitor Brightness.
    public var isMonitorBrightnessSynced = false
    /// Concise Monitor Brightness summary without monitor names or serial numbers.
    public var monitorBrightnessSummary = "Monitor Brightness"
    /// Menu Bar Organizer & Auto-Hide Spacer HUD controller; zero status items/timers while disabled.
    @ObservationIgnored public var menuBarOrganizer: MenuBarOrganizerController?
    /// Whether the Menu Bar Organizer HUD panel is currently visible.
    public var isMenuBarOrganizerVisible = false
    /// Whether the Menu Bar Organizer status items are enabled.
    public var isMenuBarOrganizerEnabled = false
    /// Whether left menu bar icons are currently collapsed.
    public var isMenuBarOrganizerCollapsed = false
    /// Concise Menu Bar Organizer summary (`Menu Bar Organizer · Disabled/Expanded/Collapsed`).
    public var menuBarOrganizerSummary = "Menu Bar Organizer \u{00B7} Disabled"
    /// Quick Animated GIF Screen Recorder HUD controller; zero timers/panels while idle.
    @ObservationIgnored public var screenRecorder: ScreenRecorderController?
    /// Whether the Quick GIF Screen Recorder HUD panel is currently visible.
    public var isScreenRecorderVisible = false
    /// Whether a screen recording or countdown is currently active.
    public var isScreenRecordingActive = false
    /// Concise Screen Recorder summary (`GIF Recorder` / `REC 00:04` / `Recorder · Saved`).
    public var screenRecorderSummary = "GIF Recorder"
    /// Local Voice Note & Offline On-Device Dictation HUD controller; zero mic/panel while idle.
    @ObservationIgnored public var voiceNote: VoiceNoteController?
    /// Whether the Local Voice Note HUD panel is currently visible.
    public var isVoiceNoteVisible = false
    /// Whether offline on-device dictation is currently listening.
    public var isVoiceNoteListening = false
    /// Concise Local Voice Note summary without transcript text, notes, device names, or paths.
    public var voiceNoteSummary = "Voice Note"

    /// Release channel read from `Info.plist` (`stable` or `nightly`).
    public var releaseChannel: AppReleaseChannel = .current
    /// User-selected update track (`stable` or `nightly`), defaulting to `releaseChannel`.
    public var selectedUpdateTrack: AppReleaseChannel = AppReleaseChannel.selectedTrack()
    /// Short commit SHA read from `Info.plist` (`FlashBuildCommit`), nil in local dev builds.
    public var buildCommit: String? = AppReleaseChannel.buildCommit()
    /// Background auto-updater status rendered quietly in the Menu Bar popover and launcher footer.
    public var updateState: UpdateState = .idle
    @ObservationIgnored public var widgetLiveCoordinator: WidgetLiveCoordinator?

    public init() {}

    /// The one status line, most serious first.
    public var statusLine: String? {
        startError ?? hotkeyState.message ?? actionError ?? openError
            ?? (commandHotkeyFailures > 0 ? StatusText.shortcutsNotRegistered(commandHotkeyFailures) : nil)
            ?? backgroundError
    }

    /// Records the result of an action: a failure line, or a success that clears its kind's line.
    public func actionFinished(_ text: String?, kind: ActionFailureKind) {
        if let text {
            actionError = text
            actionErrorKind = kind
        } else if actionErrorKind == kind || (kind == .system && actionErrorKind == .automationDenied) {
            actionError = nil
            actionErrorKind = nil
        }
    }

    public var menuItems: [MenuItem] {
        var items: [MenuItem] = [
            .open(title: hotkeyDisplay.map { "Open Flash (\($0))" } ?? "Open Flash"),
            .expandSnippets(on: isExpandOn), .welcome, .settings,
        ]
        if accountNeedsAttention {
            items.append(.accountAttention)
        }
        if developerMode {
            items.append(.localPlugins(installedPlugins))
        }
        if let statusLine {
            let isAutomationStatus =
                startError == nil && hotkeyState.message == nil && actionError != nil
                && actionErrorKind == .automationDenied
            items.append(isAutomationStatus ? .automation(statusLine) : .status(statusLine))
        }
        if let line = StatusText.snippetLine(snippetStatus) {
            items.append(snippetStatus == .needsPermission ? .permission(line) : .status(line))
        }
        if isPasteRefused {
            items.append(.status(StatusText.longSnippetsNeedClipboard))
        }
        if let line = StatusText.clipboardLine(pasteboardState) {
            items.append(.status(line))
        }
        for line in filesLines {
            items.append(line.isAccessLine ? .filesAccess(line.text) : .status(line.text))
        }
        if let hotkeyNote {
            items.append(.note(hotkeyNote))
        }
        items.append(.openLogFolder)
        items.append(.quit)
        return items
    }
}
