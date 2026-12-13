import AppKit
import Carbon
import CoreServices
import Foundation
import IOKit.pwr_mgt

/// Outcome of running a system command; distinguishes Automation refusal from other failures so
/// the app can show the Automation sheet and menu link.
public enum SystemCommandOutcome: Equatable, Sendable {
    case succeeded
    case failed(String)
    case denied(String, target: String)

    public var failureText: String? {
        switch self {
        case .succeeded: return nil
        case .failed(let text), .denied(let text, _): return text
        }
    }
}

/// Runs the system commands the core names. No command asks for confirmation: choosing it is the
/// confirmation, matching standard launcher behavior.
@MainActor
public protocol SystemCommandRunner: AnyObject {
    /// Runs `name`; `done` gets the outcome.
    func run(_ name: String, done: @escaping @MainActor (SystemCommandOutcome) -> Void)
}

/// Writes `system <name>` to the timing log and runs nothing, so the real-app suite can press
/// Enter on Restart without restarting the Mac. Only with `--timing-file`.
@MainActor
public final class RecordingRunner: SystemCommandRunner {
    private let probe: TimingProbe

    public init(probe: TimingProbe) {
        self.probe = probe
    }

    public func run(_ name: String, done: @escaping @MainActor (SystemCommandOutcome) -> Void) {
        probe.write("system \(name)")
        done(.succeeded)
    }
}

/// One mounted volume as Eject All sees it.
public struct MountedVolume: Equatable, Sendable {
    public var url: URL
    public var name: String
    public var isEjectable: Bool
    public var isBrowsable: Bool
    public var isRoot: Bool
}

/// Dependencies needed by `LiveSystemRunner` to post the lock-screen shortcut.
public struct LockKeyServices {
    public var poster: EventPoster
    public var layout: KeyLayout
    public var scheduler: Scheduler

    public init(poster: EventPoster, layout: KeyLayout, scheduler: Scheduler) {
        self.poster = poster
        self.layout = layout
        self.scheduler = scheduler
    }
}

/// The OS calls behind the routes; a spy in the tests. The blocking ones are called off the main
/// thread by the runner.
public protocol SystemPlatform: AnyObject, Sendable {
    /// `IOPMSleepSystem`; an `IOReturn`.
    func sleepSystem() -> Int32
    /// Runs a tool and returns its exit status.
    func runTool(_ path: String, arguments: [String]) -> Int32
    /// The mounted volumes with the keys Eject All reads, hidden volumes skipped.
    func mountedVolumes() -> [MountedVolume]
    /// Whether `url` is still a mounted volume.
    func isMounted(_ url: URL) -> Bool
    /// Unmounts and ejects; nil on success, else the error code.
    func eject(_ url: URL) -> Int?
    /// Opens an app by path; the completion gets whether it opened.
    @MainActor func openApplication(at path: String, completion: @escaping @MainActor (Bool) -> Void)
}

/// The routes of every system command.
@MainActor
public final class LiveSystemRunner: SystemCommandRunner {
    public static let screenSaverPath = "/System/Library/CoreServices/ScreenSaverEngine.app"
    public nonisolated static let finderTrash: AppleEventRequest =
        AutomationTarget.feature(commandID: "system.empty_trash")?.feature.request
        ?? AppleEventRequest(
            eventClass: AEEventClass(fourCharCode("fndr")), eventID: AEEventID(fourCharCode("empt")),
            target: .bundle("com.apple.finder"), waitsForReply: true)

    private let platform: SystemPlatform
    private let channel: AppleEventChannel
    private let appearance: SystemAppearance
    private let panes: PaneNames
    private let gate: PostEventGate
    private let poster: EventPoster
    private let layout: KeyLayout
    private let scheduler: Scheduler
    private let log: LogSink
    private let audio: AudioVolumeController
    private let mediaKeys: MediaKeys
    private let appCommander: AppCommander
    private let hiddenFiles: HiddenFilesController
    private let wifi: WifiNetworks
    private let queue = DispatchQueue(label: "flash.system", qos: .utility)

    public init(
        platform: SystemPlatform, gate: PostEventGate, lockKeys: LockKeyServices, log: LogSink,
        channel: AppleEventChannel? = nil,
        panes: PaneNames = .current,
        audioOutput: AudioOutput = CoreAudioOutput(),
        appCommander: AppCommander = SystemAppCommander(),
        hiddenFiles: HiddenFilesController? = nil,
        wifi: WifiNetworks = MacWifiNetworks()
    ) {
        self.platform = platform
        let resolvedChannel =
            channel ?? AppleEventChannel(platform: MacAppleEventPlatform(), scheduler: lockKeys.scheduler)
        self.channel = resolvedChannel
        self.panes = panes
        self.appearance = SystemAppearance(channel: resolvedChannel, panes: panes)
        self.gate = gate
        self.poster = lockKeys.poster
        self.layout = lockKeys.layout
        self.scheduler = lockKeys.scheduler
        self.log = log
        self.audio = AudioVolumeController(output: audioOutput)
        self.mediaKeys = MediaKeys(gate: gate, poster: lockKeys.poster, log: log)
        self.appCommander = appCommander
        self.hiddenFiles =
            hiddenFiles
            ?? HiddenFilesController(
                preferences: SystemFinderPreferences(), runningApps: SystemRunningApps(),
                performer: WorkspacePerformer(), scheduler: lockKeys.scheduler, log: log)
        self.wifi = wifi
    }

    /// The loginwindow event of a power command, read from `AutomationTarget.all`.
    public nonisolated static func loginwindowEvent(_ name: String) -> AppleEventRequest? {
        AutomationTarget.feature(commandID: "system.\(name)")?.feature.request
    }

    /// The volumes Eject All ejects: ejectable, shown in the Finder and not the start-up disk.
    /// Some SSDs report themselves as not ejectable; they are left alone.
    public nonisolated static func ejectable(_ volumes: [MountedVolume]) -> [MountedVolume] {
        volumes.filter { $0.isEjectable && $0.isBrowsable && !$0.isRoot }
    }

    public func run(_ name: String, done: @escaping @MainActor (SystemCommandOutcome) -> Void) {
        log.write(.info, "system command \(name)")
        switch name {
        case "sleep":
            offMain(
                { $0.sleepSystem() },
                then: { status in
                    done(status == 0 ? .succeeded : .failed("Sleep failed (error \(status))"))
                })
        case "lock":
            guard gate.allow() else {
                done(.failed(PostEventGate.missingText))
                return
            }
            postLockKeys(poster: poster, layout: layout, scheduler: scheduler) { [log] in
                log.write(.info, "lock posted")
                done(.succeeded)
            }
        case "empty_trash":
            runEmptyTrash(done: done)
        case "restart", "shut_down", "log_out":
            runPowerCommand(name, done: done)
        case "toggle_dark_mode":
            appearance.toggleDarkMode(done: done)
        case "screen_saver":
            platform.openApplication(at: Self.screenSaverPath) { opened in
                done(opened ? .succeeded : .failed("The screen saver could not start"))
            }
        case "sleep_displays":
            offMain(
                { $0.runTool("/usr/bin/pmset", arguments: ["displaysleepnow"]) },
                then: { status in
                    done(status == 0 ? .succeeded : .failed("Sleep Displays failed (exit \(status))"))
                })
        case "eject_all":
            ejectAll(done: done)
        case "volume_up", "volume_down", "toggle_mute":
            runAudio(name, done: done)
        case "play_pause", "next_track", "previous_track":
            if let failure = mediaKeys.post(commandName: name) {
                done(.failed(failure))
            } else {
                done(.succeeded)
            }
        case "quit_all_apps":
            let sent = appCommander.quitAllApps()
            log.write(.info, "quit all apps sent=\(sent)")
            done(.succeeded)
        case "show_desktop":
            appCommander.showDesktop()
            done(.succeeded)
        case "unhide_all_apps":
            appCommander.unhideAllApps()
            done(.succeeded)
        case "toggle_hidden_files":
            hiddenFiles.toggle { failure in
                done(failure.map(SystemCommandOutcome.failed) ?? .succeeded)
            }
        case "wifi_on", "wifi_off", "wifi_toggle":
            runWifiPower(name, done: done)
        default:
            log.write(.info, "unknown system command")
            done(.succeeded)
        }
    }

    private func runWifiPower(_ name: String, done: @escaping @MainActor (SystemCommandOutcome) -> Void) {
        let wifi = self.wifi
        let log = self.log
        queue.async {
            let (targetOn, ok): (Bool, Bool)
            switch name {
            case "wifi_on": (targetOn, ok) = (true, wifi.setPower(true))
            case "wifi_off": (targetOn, ok) = (false, wifi.setPower(false))
            default: (targetOn, ok) = wifi.togglePower()
            }
            Task { @MainActor in
                log.write(.info, "wifi power on=\(targetOn ? 1 : 0) ok=\(ok ? 1 : 0) late=0")
                if ok {
                    done(.succeeded)
                } else {
                    done(.failed(targetOn ? "Could not turn Wi-Fi on" : "Could not turn Wi-Fi off"))
                }
            }
        }
    }

    private func runEmptyTrash(done: @escaping @MainActor (SystemCommandOutcome) -> Void) {
        guard let pair = AutomationTarget.feature(commandID: "system.empty_trash") else {
            done(.failed("Empty Trash failed"))
            return
        }
        channel.send(pair.feature.request, startsWithoutWindow: pair.target.startsWithoutWindow) { [panes] outcome in
            switch outcome {
            case .sent:
                done(.succeeded)
            case .denied:
                done(.denied(AutomationText.deniedStatus(target: pair.target, panes: panes), target: pair.target.id))
            case .notRunning:
                done(.failed(AutomationText.notRunning(pair.target)))
            case .didNotStart:
                done(.failed(AutomationText.didNotStart))
            case .failed(let status):
                done(.failed("Empty Trash failed (error \(status))"))
            }
        }
    }

    private func runPowerCommand(_ name: String, done: @escaping @MainActor (SystemCommandOutcome) -> Void) {
        guard let pair = AutomationTarget.feature(commandID: "system.\(name)") else { return }
        let title = ["restart": "Restart", "shut_down": "Shut Down", "log_out": "Log Out"][name] ?? name
        channel.send(pair.feature.request, startsWithoutWindow: false) { [panes] outcome in
            switch outcome {
            case .sent:
                done(.succeeded)
            case .failed(let status) where status == Int32(errAETimeout):
                // A timeout means loginwindow took the event and the sequence runs; an app may
                // still cancel it, which is not Flash's error either.
                done(.succeeded)
            case .denied:
                done(.denied(AutomationText.deniedStatus(target: pair.target, panes: panes), target: pair.target.id))
            case .notRunning:
                done(.failed(AutomationText.notRunning(pair.target)))
            case .didNotStart:
                done(.failed(AutomationText.didNotStart))
            case .failed(let status):
                done(.failed("\(title) failed (error \(status))"))
            }
        }
    }

    private func runAudio(_ name: String, done: @escaping @MainActor (SystemCommandOutcome) -> Void) {
        let controller = audio
        let log = self.log
        queue.async {
            let result: (failure: String?, status: OSStatus)
            switch name {
            case "volume_up": result = controller.volumeUp()
            case "volume_down": result = controller.volumeDown()
            default: result = controller.toggleMute()
            }
            Task { @MainActor in
                if result.status != noErr {
                    log.write(.error, "audio \(name) status=\(result.status)")
                }
                done(result.failure.map(SystemCommandOutcome.failed) ?? .succeeded)
            }
        }
    }

    private func ejectAll(done: @escaping @MainActor (SystemCommandOutcome) -> Void) {
        let platform = self.platform
        let log = self.log
        queue.async {
            var ejected = 0
            var failed: [String] = []
            for volume in Self.ejectable(platform.mountedVolumes()) {
                // A second partition of a device ejected a moment ago is gone with it: one device
                // counts once.
                guard platform.isMounted(volume.url) else { continue }
                if platform.eject(volume.url) == nil {
                    ejected += 1
                } else {
                    failed.append(volume.name)
                }
            }
            let text: String
            if ejected == 0, failed.isEmpty {
                text = "No disks to eject"
            } else if failed.isEmpty {
                text = "Ejected \(ejected)"
            } else {
                text = "Ejected \(ejected); could not eject: \(failed.joined(separator: ", "))"
            }
            let count = failed.count
            Task { @MainActor in
                // Counts only: volume names are the user's and stay in the status line.
                log.write(.info, "eject all: \(ejected) ejected, \(count) failed")
                done(failed.isEmpty && ejected > 0 ? .succeeded : .failed(text))
            }
        }
    }

    // Blocking calls (Apple events, pmset, IOKit) run on a utility queue and report back on the
    // main actor.
    private func offMain(
        _ work: @escaping @Sendable (SystemPlatform) -> Int32, then: @escaping @MainActor (Int32) -> Void
    ) {
        let platform = self.platform
        queue.async {
            let status = work(platform)
            Task { @MainActor in then(status) }
        }
    }
}

/// A four-letter code as an OSType.
public func fourCharCode(_ text: String) -> FourCharCode {
    text.utf8.prefix(4).reduce(0) { ($0 << 8) | FourCharCode($1) }
}

/// The real OS calls.
public final class MacSystemPlatform: SystemPlatform {
    public init() {}

    public func sleepSystem() -> Int32 {
        let port = IOPMFindPowerManagement(kIOMainPortDefault)
        if port != 0 {
            defer { IOServiceClose(port) }
            let status = IOPMSleepSystem(port)
            if status == 0 {
                return 0
            }
        }
        return runTool("/usr/bin/pmset", arguments: ["sleepnow"])
    }

    /// The volume query of Eject All. The browsable key must be asked for, or `browsable` reads
    /// false for every volume; hidden volumes (simulator images) are skipped by the system first.
    public static let volumeKeys: [URLResourceKey] = [
        .volumeIsEjectableKey, .volumeIsBrowsableKey, .volumeIsRootFileSystemKey, .volumeLocalizedNameKey,
    ]
    public static let volumeOptions: FileManager.VolumeEnumerationOptions = [.skipHiddenVolumes]

    public func runTool(_ path: String, arguments: [String]) -> Int32 {
        let process = Process()
        process.executableURL = URL(filePath: path)
        process.arguments = arguments
        do {
            try process.run()
        } catch {
            return -1
        }
        process.waitUntilExit()
        return process.terminationStatus
    }

    public func mountedVolumes() -> [MountedVolume] {
        withMaterializationOff {
            let keys = Self.volumeKeys
            let urls =
                FileManager.default.mountedVolumeURLs(
                    includingResourceValuesForKeys: keys, options: Self.volumeOptions)
                ?? []
            return urls.compactMap { url in
                guard let values = try? url.resourceValues(forKeys: Set(keys)) else { return nil }
                return MountedVolume(
                    url: url, name: values.volumeLocalizedName ?? url.lastPathComponent,
                    isEjectable: values.volumeIsEjectable ?? false, isBrowsable: values.volumeIsBrowsable ?? false,
                    isRoot: values.volumeIsRootFileSystem ?? false)
            }
        }
    }

    public func isMounted(_ url: URL) -> Bool {
        let mounted = FileManager.default.mountedVolumeURLs(includingResourceValuesForKeys: nil, options: []) ?? []
        return mounted.contains { $0.standardizedFileURL == url.standardizedFileURL }
    }

    public func eject(_ url: URL) -> Int? {
        do {
            // "can be safely called from any thread".
            try NSWorkspace.shared.unmountAndEjectDevice(at: url)
            return nil
        } catch {
            return (error as NSError).code
        }
    }

    @MainActor
    public func openApplication(at path: String, completion: @escaping @MainActor (Bool) -> Void) {
        NSWorkspace.shared.openApplication(
            at: URL(filePath: path, directoryHint: .isDirectory), configuration: NSWorkspace.OpenConfiguration()
        ) { _, error in
            let opened = error == nil
            Task { @MainActor in completion(opened) }
        }
    }
}
