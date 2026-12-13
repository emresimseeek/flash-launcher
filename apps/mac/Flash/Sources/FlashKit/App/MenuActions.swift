import Foundation

/// What the menu items do; the app delegate provides them.
public struct MenuActions {
    public var open: @MainActor () -> Void
    public var settings: @MainActor () -> Void
    public var openLogFolder: @MainActor () -> Void
    public var quit: @MainActor () -> Void
    public var setExpand: @MainActor (Bool) -> Void
    public var welcome: @MainActor () -> Void
    public var permission: @MainActor () -> Void
    public var filesSettings: @MainActor () -> Void
    public var appActionsSettings: @MainActor () -> Void
    public var accountSettings: @MainActor () -> Void
    public var installPlugin: @MainActor () -> Void
    public var installGitPlugin: @MainActor () -> Void
    public var installCli: @MainActor () -> Void
    public var installBoxPlugin: @MainActor () -> Void
    public var installScripts: @MainActor () -> Void
    public var setPluginEnabled: @MainActor (String, Bool) -> Void
    public var removePlugin: @MainActor (String) -> Void
    public var openScope: @MainActor (String) -> Void
    public var toggleActiveTimer: @MainActor (UInt64) -> Void
    public var copyLatestClipboard: @MainActor (String) -> Void
    public var openScreenRuler: @MainActor () -> Void
    public var toggleFocusDim: @MainActor () -> Void
    public var stepFocusDim: @MainActor (Bool) -> Void
    public var applyFocusDimPreset: @MainActor (FocusDimPreset) -> Void
    public var toggleMenuBarMonitor: @MainActor () -> Void
    public var setMenuBarMonitorMode: @MainActor (MenuBarMonitorMode) -> Void
    public var openSnapZones: @MainActor () -> Void
    public var toggleMicMute: @MainActor () -> Void
    public var setMicMuted: @MainActor (Bool) -> Void
    public var refreshMicMute: @MainActor () -> Void
    public var readAloud: @MainActor () -> Void
    public var stopReadAloud: @MainActor () -> Void
    public var toggleNightDim: @MainActor () -> Void
    public var applyNightDimPreset: @MainActor (NightDimPreset) -> Void
    public var stepNightDim: @MainActor (Bool) -> Void
    public var stepNightWarmth: @MainActor (Bool) -> Void
    public var resetNightDim: @MainActor () -> Void
    public var toggleCursorSpotlight: @MainActor () -> Void
    public var cycleCursorSpotlightStyle: @MainActor () -> Void
    public var setCursorSpotlightStyle: @MainActor (CursorSpotlightStyle) -> Void
    public var adjustCursorSpotlightRadius: @MainActor (Bool) -> Void
    public var toggleFloatingTimer: @MainActor () -> Void
    public var startFloatingTimerPreset: @MainActor (FloatingTimerPreset) -> Void
    public var startFloatingStopwatch: @MainActor () -> Void
    public var toggleFloatingTimerPlayPause: @MainActor () -> Void
    public var extendFloatingTimer: @MainActor (Int) -> Void
    public var resetFloatingTimer: @MainActor () -> Void
    public var toggleColorLoupe: @MainActor () -> Void
    public var pickColorLoupe: @MainActor (ColorLoupePickTarget) -> Void
    public var cycleColorLoupeFormat: @MainActor () -> Void
    public var swapColorLoupePair: @MainActor () -> Void
    public var toggleDisplayInspector: @MainActor () -> Void
    public var teleportWindowNextDisplay: @MainActor () -> Void
    public var copyDisplaySpecs: @MainActor () -> Void
    public var toggleKeyVisualizer: @MainActor () -> Void
    public var toggleKeyVisualizerMode: @MainActor () -> Void
    public var startBreakCurtain: @MainActor (BreakPreset) -> Void
    public var skipBreakCurtain: @MainActor () -> Void
    public var toggleTeleprompter: @MainActor () -> Void
    public var pasteTeleprompterScript: @MainActor () -> Void
    public var toggleScreenDraw: @MainActor () -> Void
    public var startQuickScreenshot: @MainActor () -> Void
    public var toggleAmbientNoisePanel: @MainActor () -> Void
    public var toggleAmbientNoisePlayback: @MainActor () -> Void
    public var selectAmbientNoisePreset: @MainActor (AmbientPreset) -> Void
    public var toggleWorldClock: @MainActor () -> Void
    public var copyWorldClockTimes: @MainActor () -> Void
    public var selectWorldClockPreset: @MainActor (WorldClockPreset) -> Void
    public var toggleQuickChecklist: @MainActor () -> Void
    public var copyQuickChecklistMarkdown: @MainActor () -> Void
    public var clearQuickChecklistDone: @MainActor () -> Void
    public var toggleAutoThemePanel: @MainActor () -> Void
    public var toggleAutoThemeSchedule: @MainActor () -> Void
    public var applyAutoThemeLight: @MainActor () -> Void
    public var applyAutoThemeDark: @MainActor () -> Void
    public var toggleBluetoothHud: @MainActor () -> Void
    public var refreshBluetoothHud: @MainActor () -> Void
    public var toggleVideoTools: @MainActor () -> Void
    public var openVideoToolsCompress: @MainActor () -> Void
    public var openVideoToolsExtractAudio: @MainActor () -> Void
    public var toggleBatteryHealth: @MainActor () -> Void
    public var refreshBatteryHealth: @MainActor () -> Void
    public var selectBatteryChargeTarget: @MainActor (BatteryChargeTarget) -> Void
    public var toggleCameraMirror: @MainActor () -> Void
    public var toggleCameraMirrorRingLight: @MainActor () -> Void
    public var toggleVisualSwitcher: @MainActor () -> Void
    public var openOrAdvanceVisualSwitcher: @MainActor () -> Void
    public var toggleFileLocksmith: @MainActor () -> Void
    public var inspectClipboardPathInFileLocksmith: @MainActor () -> Void
    public var toggleAudioMixer: @MainActor () -> Void
    public var openAudioMixerTab: @MainActor (AudioMixerTab) -> Void
    public var toggleMonitorBrightness: @MainActor () -> Void
    public var toggleMonitorBrightnessSync: @MainActor () -> Void
    public var applyMonitorBrightnessPreset: @MainActor (MonitorBrightnessPreset) -> Void
    public var resetMonitorBrightnessAll: @MainActor () -> Void
    public var toggleMenuBarOrganizerHud: @MainActor () -> Void
    public var toggleMenuBarOrganizerEnabled: @MainActor () -> Void
    public var toggleMenuBarOrganizerCollapsed: @MainActor () -> Void
    public var toggleScrollStitcher: @MainActor () -> Void
    public var pasteFrameIntoScrollStitcher: @MainActor () -> Void
    public var toggleScreenRecorderHud: @MainActor () -> Void
    public var toggleScreenRecorderCapture: @MainActor () -> Void
    public var toggleVoiceNoteHud: @MainActor () -> Void
    public var toggleVoiceNoteDictation: @MainActor () -> Void
    public var checkForUpdates: @MainActor () -> Void
    public var installUpdate: @MainActor () -> Void
    public var openUpdateNotes: @MainActor () -> Void
    public var openWhatsNew: @MainActor () -> Void
    /// Flash Focus and Dictation; set after `init`, so the long initializer stays as it is.
    public var focusPauseResume: @MainActor () -> Void = {}
    public var focusSnooze: @MainActor (Int) -> Void = { _ in }
    public var focusComplete: @MainActor () -> Void = {}
    /// Flash MCP Hub; set after `init`.
    public var openMcpHub: @MainActor () -> Void = {}
    public var toggleMcpGateway: @MainActor () -> Void = {}

    public init(
        open: @escaping @MainActor () -> Void, settings: @escaping @MainActor () -> Void = {},
        openLogFolder: @escaping @MainActor () -> Void, quit: @escaping @MainActor () -> Void,
        setExpand: @escaping @MainActor (Bool) -> Void = { _ in }, welcome: @escaping @MainActor () -> Void = {},
        permission: @escaping @MainActor () -> Void = {}, filesSettings: @escaping @MainActor () -> Void = {},
        appActionsSettings: @escaping @MainActor () -> Void = {},
        accountSettings: @escaping @MainActor () -> Void = {},
        installPlugin: @escaping @MainActor () -> Void = {},
        installGitPlugin: @escaping @MainActor () -> Void = {},
        installCli: @escaping @MainActor () -> Void = {},
        installBoxPlugin: @escaping @MainActor () -> Void = {},
        installScripts: @escaping @MainActor () -> Void = {},
        setPluginEnabled: @escaping @MainActor (String, Bool) -> Void = { _, _ in },
        removePlugin: @escaping @MainActor (String) -> Void = { _ in },
        openScope: @escaping @MainActor (String) -> Void = { _ in },
        toggleActiveTimer: @escaping @MainActor (UInt64) -> Void = { _ in },
        copyLatestClipboard: @escaping @MainActor (String) -> Void = { _ in },
        openScreenRuler: @escaping @MainActor () -> Void = {},
        toggleFocusDim: @escaping @MainActor () -> Void = {},
        stepFocusDim: @escaping @MainActor (Bool) -> Void = { _ in },
        applyFocusDimPreset: @escaping @MainActor (FocusDimPreset) -> Void = { _ in },
        toggleMenuBarMonitor: @escaping @MainActor () -> Void = {},
        setMenuBarMonitorMode: @escaping @MainActor (MenuBarMonitorMode) -> Void = { _ in },
        openSnapZones: @escaping @MainActor () -> Void = {},
        toggleMicMute: @escaping @MainActor () -> Void = {},
        setMicMuted: @escaping @MainActor (Bool) -> Void = { _ in },
        refreshMicMute: @escaping @MainActor () -> Void = {},
        readAloud: @escaping @MainActor () -> Void = {},
        stopReadAloud: @escaping @MainActor () -> Void = {},
        toggleNightDim: @escaping @MainActor () -> Void = {},
        applyNightDimPreset: @escaping @MainActor (NightDimPreset) -> Void = { _ in },
        stepNightDim: @escaping @MainActor (Bool) -> Void = { _ in },
        stepNightWarmth: @escaping @MainActor (Bool) -> Void = { _ in },
        resetNightDim: @escaping @MainActor () -> Void = {},
        toggleCursorSpotlight: @escaping @MainActor () -> Void = {},
        cycleCursorSpotlightStyle: @escaping @MainActor () -> Void = {},
        setCursorSpotlightStyle: @escaping @MainActor (CursorSpotlightStyle) -> Void = { _ in },
        adjustCursorSpotlightRadius: @escaping @MainActor (Bool) -> Void = { _ in },
        toggleFloatingTimer: @escaping @MainActor () -> Void = {},
        startFloatingTimerPreset: @escaping @MainActor (FloatingTimerPreset) -> Void = { _ in },
        startFloatingStopwatch: @escaping @MainActor () -> Void = {},
        toggleFloatingTimerPlayPause: @escaping @MainActor () -> Void = {},
        extendFloatingTimer: @escaping @MainActor (Int) -> Void = { _ in },
        resetFloatingTimer: @escaping @MainActor () -> Void = {},
        toggleColorLoupe: @escaping @MainActor () -> Void = {},
        pickColorLoupe: @escaping @MainActor (ColorLoupePickTarget) -> Void = { _ in },
        cycleColorLoupeFormat: @escaping @MainActor () -> Void = {},
        swapColorLoupePair: @escaping @MainActor () -> Void = {},
        toggleDisplayInspector: @escaping @MainActor () -> Void = {},
        teleportWindowNextDisplay: @escaping @MainActor () -> Void = {},
        copyDisplaySpecs: @escaping @MainActor () -> Void = {},
        toggleKeyVisualizer: @escaping @MainActor () -> Void = {},
        toggleKeyVisualizerMode: @escaping @MainActor () -> Void = {},
        startBreakCurtain: @escaping @MainActor (BreakPreset) -> Void = { _ in },
        skipBreakCurtain: @escaping @MainActor () -> Void = {},
        toggleTeleprompter: @escaping @MainActor () -> Void = {},
        pasteTeleprompterScript: @escaping @MainActor () -> Void = {},
        toggleScreenDraw: @escaping @MainActor () -> Void = {},
        startQuickScreenshot: @escaping @MainActor () -> Void = {},
        toggleAmbientNoisePanel: @escaping @MainActor () -> Void = {},
        toggleAmbientNoisePlayback: @escaping @MainActor () -> Void = {},
        selectAmbientNoisePreset: @escaping @MainActor (AmbientPreset) -> Void = { _ in },
        toggleWorldClock: @escaping @MainActor () -> Void = {},
        copyWorldClockTimes: @escaping @MainActor () -> Void = {},
        selectWorldClockPreset: @escaping @MainActor (WorldClockPreset) -> Void = { _ in },
        toggleQuickChecklist: @escaping @MainActor () -> Void = {},
        copyQuickChecklistMarkdown: @escaping @MainActor () -> Void = {},
        clearQuickChecklistDone: @escaping @MainActor () -> Void = {},
        toggleAutoThemePanel: @escaping @MainActor () -> Void = {},
        toggleAutoThemeSchedule: @escaping @MainActor () -> Void = {},
        applyAutoThemeLight: @escaping @MainActor () -> Void = {},
        applyAutoThemeDark: @escaping @MainActor () -> Void = {},
        toggleBluetoothHud: @escaping @MainActor () -> Void = {},
        refreshBluetoothHud: @escaping @MainActor () -> Void = {},
        toggleVideoTools: @escaping @MainActor () -> Void = {},
        openVideoToolsCompress: @escaping @MainActor () -> Void = {},
        openVideoToolsExtractAudio: @escaping @MainActor () -> Void = {},
        toggleBatteryHealth: @escaping @MainActor () -> Void = {},
        refreshBatteryHealth: @escaping @MainActor () -> Void = {},
        selectBatteryChargeTarget: @escaping @MainActor (BatteryChargeTarget) -> Void = { _ in },
        toggleCameraMirror: @escaping @MainActor () -> Void = {},
        toggleCameraMirrorRingLight: @escaping @MainActor () -> Void = {},
        toggleVisualSwitcher: @escaping @MainActor () -> Void = {},
        openOrAdvanceVisualSwitcher: @escaping @MainActor () -> Void = {},
        toggleFileLocksmith: @escaping @MainActor () -> Void = {},
        inspectClipboardPathInFileLocksmith: @escaping @MainActor () -> Void = {},
        toggleAudioMixer: @escaping @MainActor () -> Void = {},
        openAudioMixerTab: @escaping @MainActor (AudioMixerTab) -> Void = { _ in },
        toggleMonitorBrightness: @escaping @MainActor () -> Void = {},
        toggleMonitorBrightnessSync: @escaping @MainActor () -> Void = {},
        applyMonitorBrightnessPreset: @escaping @MainActor (MonitorBrightnessPreset) -> Void = { _ in },
        resetMonitorBrightnessAll: @escaping @MainActor () -> Void = {},
        toggleMenuBarOrganizerHud: @escaping @MainActor () -> Void = {},
        toggleMenuBarOrganizerEnabled: @escaping @MainActor () -> Void = {},
        toggleMenuBarOrganizerCollapsed: @escaping @MainActor () -> Void = {},
        toggleScrollStitcher: @escaping @MainActor () -> Void = {},
        pasteFrameIntoScrollStitcher: @escaping @MainActor () -> Void = {},
        toggleScreenRecorderHud: @escaping @MainActor () -> Void = {},
        toggleScreenRecorderCapture: @escaping @MainActor () -> Void = {},
        toggleVoiceNoteHud: @escaping @MainActor () -> Void = {},
        toggleVoiceNoteDictation: @escaping @MainActor () -> Void = {},
        checkForUpdates: @escaping @MainActor () -> Void = {},
        installUpdate: @escaping @MainActor () -> Void = {},
        openUpdateNotes: @escaping @MainActor () -> Void = {},
        openWhatsNew: @escaping @MainActor () -> Void = {}
    ) {
        self.open = open
        self.settings = settings
        self.openLogFolder = openLogFolder
        self.quit = quit
        self.setExpand = setExpand
        self.welcome = welcome
        self.permission = permission
        self.filesSettings = filesSettings
        self.appActionsSettings = appActionsSettings
        self.accountSettings = accountSettings
        self.installPlugin = installPlugin
        self.installGitPlugin = installGitPlugin
        self.installCli = installCli
        self.installBoxPlugin = installBoxPlugin
        self.installScripts = installScripts
        self.setPluginEnabled = setPluginEnabled
        self.removePlugin = removePlugin
        self.openScope = openScope
        self.toggleActiveTimer = toggleActiveTimer
        self.copyLatestClipboard = copyLatestClipboard
        self.openScreenRuler = openScreenRuler
        self.toggleFocusDim = toggleFocusDim
        self.stepFocusDim = stepFocusDim
        self.applyFocusDimPreset = applyFocusDimPreset
        self.toggleMenuBarMonitor = toggleMenuBarMonitor
        self.setMenuBarMonitorMode = setMenuBarMonitorMode
        self.openSnapZones = openSnapZones
        self.toggleMicMute = toggleMicMute
        self.setMicMuted = setMicMuted
        self.refreshMicMute = refreshMicMute
        self.readAloud = readAloud
        self.stopReadAloud = stopReadAloud
        self.toggleNightDim = toggleNightDim
        self.applyNightDimPreset = applyNightDimPreset
        self.stepNightDim = stepNightDim
        self.stepNightWarmth = stepNightWarmth
        self.resetNightDim = resetNightDim
        self.toggleCursorSpotlight = toggleCursorSpotlight
        self.cycleCursorSpotlightStyle = cycleCursorSpotlightStyle
        self.setCursorSpotlightStyle = setCursorSpotlightStyle
        self.adjustCursorSpotlightRadius = adjustCursorSpotlightRadius
        self.toggleFloatingTimer = toggleFloatingTimer
        self.startFloatingTimerPreset = startFloatingTimerPreset
        self.startFloatingStopwatch = startFloatingStopwatch
        self.toggleFloatingTimerPlayPause = toggleFloatingTimerPlayPause
        self.extendFloatingTimer = extendFloatingTimer
        self.resetFloatingTimer = resetFloatingTimer
        self.toggleColorLoupe = toggleColorLoupe
        self.pickColorLoupe = pickColorLoupe
        self.cycleColorLoupeFormat = cycleColorLoupeFormat
        self.swapColorLoupePair = swapColorLoupePair
        self.toggleDisplayInspector = toggleDisplayInspector
        self.teleportWindowNextDisplay = teleportWindowNextDisplay
        self.copyDisplaySpecs = copyDisplaySpecs
        self.toggleKeyVisualizer = toggleKeyVisualizer
        self.toggleKeyVisualizerMode = toggleKeyVisualizerMode
        self.startBreakCurtain = startBreakCurtain
        self.skipBreakCurtain = skipBreakCurtain
        self.toggleTeleprompter = toggleTeleprompter
        self.pasteTeleprompterScript = pasteTeleprompterScript
        self.toggleScreenDraw = toggleScreenDraw
        self.startQuickScreenshot = startQuickScreenshot
        self.toggleAmbientNoisePanel = toggleAmbientNoisePanel
        self.toggleAmbientNoisePlayback = toggleAmbientNoisePlayback
        self.selectAmbientNoisePreset = selectAmbientNoisePreset
        self.toggleWorldClock = toggleWorldClock
        self.copyWorldClockTimes = copyWorldClockTimes
        self.selectWorldClockPreset = selectWorldClockPreset
        self.toggleQuickChecklist = toggleQuickChecklist
        self.copyQuickChecklistMarkdown = copyQuickChecklistMarkdown
        self.clearQuickChecklistDone = clearQuickChecklistDone
        self.toggleAutoThemePanel = toggleAutoThemePanel
        self.toggleAutoThemeSchedule = toggleAutoThemeSchedule
        self.applyAutoThemeLight = applyAutoThemeLight
        self.applyAutoThemeDark = applyAutoThemeDark
        self.toggleBluetoothHud = toggleBluetoothHud
        self.refreshBluetoothHud = refreshBluetoothHud
        self.toggleVideoTools = toggleVideoTools
        self.openVideoToolsCompress = openVideoToolsCompress
        self.openVideoToolsExtractAudio = openVideoToolsExtractAudio
        self.toggleBatteryHealth = toggleBatteryHealth
        self.refreshBatteryHealth = refreshBatteryHealth
        self.selectBatteryChargeTarget = selectBatteryChargeTarget
        self.toggleCameraMirror = toggleCameraMirror
        self.toggleCameraMirrorRingLight = toggleCameraMirrorRingLight
        self.toggleVisualSwitcher = toggleVisualSwitcher
        self.openOrAdvanceVisualSwitcher = openOrAdvanceVisualSwitcher
        self.toggleFileLocksmith = toggleFileLocksmith
        self.inspectClipboardPathInFileLocksmith = inspectClipboardPathInFileLocksmith
        self.toggleAudioMixer = toggleAudioMixer
        self.openAudioMixerTab = openAudioMixerTab
        self.toggleMonitorBrightness = toggleMonitorBrightness
        self.toggleMonitorBrightnessSync = toggleMonitorBrightnessSync
        self.applyMonitorBrightnessPreset = applyMonitorBrightnessPreset
        self.resetMonitorBrightnessAll = resetMonitorBrightnessAll
        self.toggleMenuBarOrganizerHud = toggleMenuBarOrganizerHud
        self.toggleMenuBarOrganizerEnabled = toggleMenuBarOrganizerEnabled
        self.toggleMenuBarOrganizerCollapsed = toggleMenuBarOrganizerCollapsed
        self.toggleScrollStitcher = toggleScrollStitcher
        self.pasteFrameIntoScrollStitcher = pasteFrameIntoScrollStitcher
        self.toggleScreenRecorderHud = toggleScreenRecorderHud
        self.toggleScreenRecorderCapture = toggleScreenRecorderCapture
        self.toggleVoiceNoteHud = toggleVoiceNoteHud
        self.toggleVoiceNoteDictation = toggleVoiceNoteDictation
        self.checkForUpdates = checkForUpdates
        self.installUpdate = installUpdate
        self.openUpdateNotes = openUpdateNotes
        self.openWhatsNew = openWhatsNew
    }
}
