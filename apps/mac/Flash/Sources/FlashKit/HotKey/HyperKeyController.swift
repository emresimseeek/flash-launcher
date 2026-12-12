import AppKit
import Carbon.HIToolbox
import CoreGraphics
import Foundation
import IOKit
import IOKit.hidsystem

/// What the Hyper Key diagnostics rows show.
public struct HyperKeyDiagnostics: Equatable, Sendable {
    public var isEnabled = false
    public var isAccessibilityGranted = false
    public var isEventTapActive = false
    public var isSecureInputActive = false
    public var karabinerDetected = false
    public var isPausedForSystemSettings = false
    public var remap: HyperRemapResult?

    public init() {}

    /// One line for the card, or nil when everything works.
    public var problem: String? {
        guard isEnabled else { return nil }
        if !isAccessibilityGranted { return "Allow Accessibility so Flash can read the Caps Lock key." }
        if remap == .conflict { return "Another key remapping is active; Flash left it alone." }
        if remap == .failed { return "Caps Lock could not be remapped." }
        if isPausedForSystemSettings { return "Paused while System Settings is in front." }
        if !isEventTapActive { return "The key listener is not running. Try Restart." }
        if isSecureInputActive { return "A password field is active; keys are protected right now." }
        return nil
    }
}

/// The settings the controller reads, so tests can hand them in directly.
public struct HyperKeySettings: Equatable, Sendable {
    public var isEnabled: Bool
    public var tapAction: HyperTapAction
    public var includeShift: Bool

    public init(isEnabled: Bool = false, tapAction: HyperTapAction = .escape, includeShift: Bool = true) {
        self.isEnabled = isEnabled
        self.tapAction = tapAction
        self.includeShift = includeShift
    }

    public init(core: CoreClient) {
        self.init(
            isEnabled: core.boolSetting("hyperkey.enabled") ?? false,
            tapAction: HyperTapAction(setting: core.stringSetting("hyperkey.tap_action")),
            includeShift: core.boolSetting("hyperkey.include_shift") ?? true)
    }
}

/// System facts the controller reads; live in the app, fixed in the tests.
@MainActor
public struct HyperKeyEnvironment {
    public var canListen: @MainActor () -> Bool
    public var isSecureInput: @MainActor () -> Bool
    public var isKarabinerPresent: @MainActor () -> Bool
    public var frontmost: @MainActor () -> String?
    public var postEscape: @Sendable () -> Void
    public var toggleCapsLock: @Sendable () -> Void

    public init(
        canListen: @escaping @MainActor () -> Bool, isSecureInput: @escaping @MainActor () -> Bool,
        isKarabinerPresent: @escaping @MainActor () -> Bool, frontmost: @escaping @MainActor () -> String?,
        postEscape: @escaping @Sendable () -> Void, toggleCapsLock: @escaping @Sendable () -> Void
    ) {
        self.canListen = canListen
        self.isSecureInput = isSecureInput
        self.isKarabinerPresent = isKarabinerPresent
        self.frontmost = frontmost
        self.postEscape = postEscape
        self.toggleCapsLock = toggleCapsLock
    }

    public static func live(access: PostEventAccess) -> HyperKeyEnvironment {
        HyperKeyEnvironment(
            canListen: { [weak access] in access?.canListen ?? false },
            isSecureInput: { IsSecureEventInputEnabled() },
            isKarabinerPresent: { KarabinerDetector.isPresent() },
            frontmost: { NSWorkspace.shared.frontmostApplication?.bundleIdentifier },
            postEscape: { HyperKeyActions.postEscape() },
            toggleCapsLock: { HyperKeyActions.toggleCapsLock() })
    }
}

/// Starts and stops the Hyper key: no remap, no tap and no thread while it is off; paused while
/// System Settings is in front (where a revoke while a tap runs can hang input).
@MainActor
public final class HyperKeyController {
    public private(set) var settings = HyperKeySettings()
    public private(set) var diagnostics = HyperKeyDiagnostics()
    public var onDiagnostics: (@MainActor (HyperKeyDiagnostics) -> Void)?
    /// The Hyper modifier mask while the key works, for the ✦ keycap; nil while it is off.
    public var hyperCarbonMask: UInt32? {
        settings.isEnabled ? HyperModifiers.carbonMask(includeShift: settings.includeShift) : nil
    }

    private let tap: HyperKeyTap
    private let remapper: HyperKeyRemapping
    private let environment: HyperKeyEnvironment
    private let log: LogSink
    private var isRemapped = false
    private var isSystemSettingsFrontmost = false
    private var startFailed = false

    public init(tap: HyperKeyTap, remapper: HyperKeyRemapping, environment: HyperKeyEnvironment, log: LogSink) {
        self.tap = tap
        self.remapper = remapper
        self.environment = environment
        self.log = log
    }

    /// New settings from the core (startup or `[hyperkey]` changed).
    public func apply(_ next: HyperKeySettings) {
        let wasEnabled = settings.isEnabled
        settings = next
        if next.isEnabled != wasEnabled { startFailed = false }
        HyperKeyDisplay.hyperCarbonMask = hyperCarbonMask
        tap.update(tapAction: next.tapAction, includeShift: next.includeShift)
        evaluate()
    }

    /// An app came to the front.
    public func activated(_ bundleID: String?) {
        let isSettings = bundleID == SnippetWatcher.systemSettingsID
        guard isSettings != isSystemSettingsFrontmost else { return }
        isSystemSettingsFrontmost = isSettings
        evaluate()
    }

    /// Accessibility may have been granted or revoked.
    public func accessMayHaveChanged() {
        startFailed = false
        evaluate()
    }

    /// The Restart button: tear everything down and start again from the current facts.
    public func restart() {
        tap.stop()
        removeRemap()
        startFailed = false
        isSystemSettingsFrontmost = environment.frontmost() == SnippetWatcher.systemSettingsID
        evaluate()
    }

    /// Quit: the mapping lasts until logout otherwise, leaving Caps Lock as F18.
    public func shutdown() {
        tap.stop()
        removeRemap()
    }

    /// Called once at launch with the key off, so a mapping left by a crash is cleared.
    public func clearStaleRemap() {
        guard !settings.isEnabled else { return }
        let remapper = remapper
        Task.detached(priority: .utility) { remapper.remove() }
    }

    private var shouldRun: Bool {
        settings.isEnabled && environment.canListen() && !isSystemSettingsFrontmost && !startFailed
    }

    private func evaluate() {
        if shouldRun {
            start()
        } else {
            tap.stop()
            // Never leave Caps Lock mapped to F18 with nothing listening for it.
            removeRemap()
        }
        refreshDiagnostics()
    }

    private func start() {
        if !isRemapped {
            let result = remapper.apply()
            diagnostics.remap = result
            guard result == .applied else {
                startFailed = true
                log.write(.warn, "hyper_key: caps lock remap not applied (\(result))")
                return
            }
            isRemapped = true
        }
        guard !tap.isRunning else { return }
        let env = environment
        do {
            try tap.start(
                machine: HyperKeyStateMachine(tapAction: settings.tapAction, includeShift: settings.includeShift),
                onTapAction: { action in
                    switch action {
                    case .escape: env.postEscape()
                    case .capsLock: env.toggleCapsLock()
                    case .none: break
                    }
                },
                onDisabled: { [weak self] in
                    DispatchQueue.main.async { MainActor.assumeIsolated { self?.refreshDiagnostics() } }
                })
        } catch {
            startFailed = true
            removeRemap()
            log.write(.warn, "hyper_key: the event tap was not created")
        }
    }

    private func removeRemap() {
        guard isRemapped else { return }
        isRemapped = false
        diagnostics.remap = nil
        remapper.remove()
    }

    public func refreshDiagnostics() {
        var next = diagnostics
        next.isEnabled = settings.isEnabled
        next.isAccessibilityGranted = environment.canListen()
        next.isEventTapActive = tap.isRunning
        next.isSecureInputActive = environment.isSecureInput()
        next.karabinerDetected = environment.isKarabinerPresent()
        next.isPausedForSystemSettings = settings.isEnabled && isSystemSettingsFrontmost
        if !settings.isEnabled { next.remap = nil }
        guard next != diagnostics else { return }
        diagnostics = next
        onDiagnostics?(next)
    }
}

/// The Hyper mask the keycap renderer shows as ✦; set by the controller.
@MainActor
public enum HyperKeyDisplay {
    public static var hyperCarbonMask: UInt32?

    /// `✦` and the key when the Hyper key is on and the combo uses exactly its modifiers; nil
    /// otherwise, so the usual modifier glyphs show.
    public static func keycapTokens(for combo: Combo, hyperMask: UInt32?) -> [String]? {
        guard combo.isHyper(mask: hyperMask) else { return nil }
        return ["\u{2726}", combo.keyDisplayName]
    }
}

/// The tap actions' system calls.
public enum HyperKeyActions {
    /// Escape, tagged as Flash's own so no Flash tap reinterprets it.
    public static func postEscape() {
        guard let source = CGEventSource(stateID: .combinedSessionState) else { return }
        source.userData = OwnEventTag.userData
        for isDown in [true, false] {
            guard let event = CGEvent(keyboardEventSource: source, virtualKey: HyperKeyCodes.escape, keyDown: isDown)
            else { continue }
            event.flags = []
            event.post(tap: .cgSessionEventTap)
        }
    }

    /// Flips the Caps Lock state through IOHIDSystem, since the physical key now sends F18.
    public static func toggleCapsLock() {
        let service = IOServiceGetMatchingService(kIOMainPortDefault, IOServiceMatching(kIOHIDSystemClass))
        guard service != 0 else { return }
        defer { IOObjectRelease(service) }
        var connect: io_connect_t = 0
        guard IOServiceOpen(service, mach_task_self_, UInt32(kIOHIDParamConnectType), &connect) == KERN_SUCCESS
        else { return }
        defer { IOServiceClose(connect) }
        var isOn = false
        guard IOHIDGetModifierLockState(connect, Int32(kIOHIDCapsLockState), &isOn) == KERN_SUCCESS else { return }
        IOHIDSetModifierLockState(connect, Int32(kIOHIDCapsLockState), !isOn)
    }
}

/// Another key remapper would fight over the same key.
public enum KarabinerDetector {
    public static let bundleIDs = [
        "org.pqrs.Karabiner-Elements.Settings", "org.pqrs.Karabiner-EventViewer", "org.pqrs.Karabiner-Menu",
    ]

    @MainActor
    public static func isPresent(
        running: [String?] = NSWorkspace.shared.runningApplications.map(\.bundleIdentifier),
        isInstalled: (String) -> Bool = { NSWorkspace.shared.urlForApplication(withBundleIdentifier: $0) != nil }
    ) -> Bool {
        let ids = Set(bundleIDs)
        if running.contains(where: { $0.map(ids.contains) ?? false }) { return true }
        return bundleIDs.prefix(2).contains(where: isInstalled)
    }
}
