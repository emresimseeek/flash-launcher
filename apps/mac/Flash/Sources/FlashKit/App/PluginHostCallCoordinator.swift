import AppKit
import Darwin
import FlashCore
import Foundation
import UniformTypeIdentifiers

/// Handles asynchronous `FlashEvent.pluginHostCall` OS RPC requests from external plugins without
/// blocking the Core search thread or the UI thread.
///
/// Under `--system-runner record`, every read and mutation returns a deterministic fake reply
/// without touching real OS windows, file pickers, Trash, audio devices, media keys, or
/// notifications. Never logs paths, window titles, URLs, queries, or app names.
@MainActor
public final class PluginHostCallCoordinator {
    /// Snapshot of the frontmost app captured before the launcher opened.
    public struct FrontAppSnapshot: Sendable, Equatable {
        public let id: String
        public let name: String
        public let pid: pid_t

        public init(id: String, name: String, pid: pid_t) {
            self.id = id
            self.name = name
            self.pid = pid
        }
    }

    private let core: any CoreClient
    private let recordMode: Bool
    private let log: any LogSink
    private let timingLine: @MainActor (String) -> Void
    private let frontAppProvider: @MainActor () -> FrontAppSnapshot?
    private let panelWindowProvider: @MainActor () -> NSWindow?
    private let appObjectReader: (any AppObjectReading)?
    private let windowAccess: any WindowAccess
    private let windowMover: WindowMover?
    private let audioDevices: (any AudioDeviceController)?
    private let mediaKeys: MediaKeys?
    private let notifier: (any Notifier)?
    let contactSource: (any ContactSource)?
    let reminderStore: (any ReminderStore)?
    let makeLookupServices: (() -> any LookupServices)?
    var lookupServices: (any LookupServices)?
    private var cachedWindows: [String: WindowHandle] = [:]
    private var tempClipboardFiles: [URL] = []
    private let pasteboard: NSPasteboard

    public init(
        core: any CoreClient,
        recordMode: Bool,
        log: any LogSink,
        timingLine: @escaping @MainActor (String) -> Void = { _ in },
        frontAppProvider: @escaping @MainActor () -> FrontAppSnapshot?,
        panelWindowProvider: @escaping @MainActor () -> NSWindow? = { nil },
        appObjectReader: (any AppObjectReading)? = nil,
        windowAccess: any WindowAccess = SystemWindowAccess(),
        windowMover: WindowMover? = nil,
        audioDevices: (any AudioDeviceController)? = nil,
        mediaKeys: MediaKeys? = nil,
        notifier: (any Notifier)? = nil,
        contactSource: (any ContactSource)? = nil,
        reminderStore: (any ReminderStore)? = nil,
        makeLookupServices: (() -> any LookupServices)? = nil,
        pasteboard: NSPasteboard = .general
    ) {
        self.core = core
        self.recordMode = recordMode
        self.log = log
        self.timingLine = timingLine
        self.frontAppProvider = frontAppProvider
        self.panelWindowProvider = panelWindowProvider
        self.appObjectReader = appObjectReader
        self.windowAccess = windowAccess
        self.windowMover = windowMover
        self.audioDevices = audioDevices
        self.mediaKeys = mediaKeys
        self.notifier = notifier
        self.contactSource = contactSource
        self.reminderStore = reminderStore
        self.makeLookupServices = makeLookupServices
        self.pasteboard = pasteboard
    }

    /// Cleans up temporary clipboard image exports created for plugin handles.
    public func cleanupTempFiles() {
        for url in tempClipboardFiles {
            try? FileManager.default.removeItem(at: url)
        }
        tempClipboardFiles.removeAll()
    }

    /// Dispatches one `FlashEvent.pluginHostCall` request asynchronously.
    public func handle(_ request: PluginHostCallRequest) {
        if recordMode {
            handleRecordMode(request)
            return
        }
        switch request.op {
        case .frontApp:
            handleFrontApp(request)
        case .frontTab:
            handleFrontTab(request)
        case .fileSelection:
            handleFileSelection(request)
        case .clipboardImage:
            handleClipboardImage(request)
        case .browserTabs:
            handleBrowserTabs(request)
        case .browserBookmarks:
            handleBrowserBookmarks(request)
        case .windowsList:
            handleWindowsList(request)
        case .windowsPlace:
            handleWindowsPlace(request)
        case .windowsFocus:
            handleWindowsFocus(request)
        case .nowPlayingGet:
            handleNowPlayingGet(request)
        case .nowPlayingCommand:
            handleNowPlayingCommand(request)
        case .audioList:
            handleAudioList(request)
        case .audioSet:
            handleAudioSet(request)
        case .filesPick:
            handleFilesPick(request)
        case .filesTrash:
            handleFilesTrash(request)
        case .appsOpenWith:
            handleAppsOpenWith(request)
        case .notifySend:
            handleNotifySend(request)
        case .remindersList:
            handleRemindersList(request)
        case .remindersCreate:
            handleRemindersCreate(request)
        case .contactsSearch:
            handleContactsSearch(request)
        case .translate:
            handleTranslate(request)
        case .defineWord:
            handleDefineWord(request)
        }
    }

    // MARK: Record mode (deterministic, zero OS side effects)

    private func handleRecordMode(_ request: PluginHostCallRequest) {
        timingLine("plugin_host_call op=\(request.op.rawValue)")
        switch request.op {
        case .frontApp:
            let app = frontAppProvider() ?? FrontAppSnapshot(id: "com.apple.TextEdit", name: "TextEdit", pid: 1001)
            replyJSON(
                request.reqID,
                status: .ok,
                object: ["app": ["id": app.id, "name": app.name, "pid": Int(app.pid)]])
        case .frontTab:
            replyJSON(
                request.reqID,
                status: .ok,
                object: [
                    "tab": [
                        "id": "safari/1/1",
                        "title": "Example",
                        "url": "https://example.com",
                        "browser": "Safari",
                        "active": true,
                    ]
                ])
        case .fileSelection:
            let paths = PluginFileSaver.pickFilesOverride() ?? []
            replyJSON(request.reqID, status: .ok, object: ["paths": paths])
        case .clipboardImage:
            replyJSON(request.reqID, status: .ok, object: ["path": NSNull()])
        case .browserTabs:
            replyJSON(
                request.reqID,
                status: .ok,
                object: [
                    "tabs": [
                        [
                            "id": "safari/1/1",
                            "title": "Example",
                            "url": "https://example.com",
                            "browser": "Safari",
                            "active": true,
                        ]
                    ]
                ])
        case .browserBookmarks:
            replyJSON(request.reqID, status: .ok, object: ["bookmarks": []])
        case .windowsList:
            replyJSON(
                request.reqID,
                status: .ok,
                object: [
                    "windows": [
                        [
                            "id": "rec-win-1",
                            "title": "Document",
                            "appName": "TextEdit",
                            "appId": "com.apple.TextEdit",
                            "pid": 1001,
                            "focused": true,
                            "minimized": false,
                        ]
                    ]
                ])
        case .nowPlayingGet:
            replyJSON(request.reqID, status: .ok, object: ["playing": NSNull()])
        case .audioList:
            replyJSON(
                request.reqID,
                status: .ok,
                object: [
                    "devices": [
                        [
                            "id": "rec-out-1",
                            "name": "Built-in Output",
                            "kind": "output",
                            "isDefault": true,
                        ]
                    ]
                ])
        case .filesPick:
            if let paths = PluginFileSaver.pickFilesOverride() {
                replyJSON(request.reqID, status: .ok, object: ["cancelled": false, "paths": paths])
            } else {
                replyJSON(request.reqID, status: .ok, object: ["cancelled": true, "paths": []])
            }
        case .windowsPlace, .windowsFocus, .nowPlayingCommand, .audioSet, .filesTrash, .appsOpenWith, .notifySend:
            replyRaw(request.reqID, status: .ok, payload: "{}")
        case .remindersList:
            replyJSON(
                request.reqID,
                status: .ok,
                object: [
                    "reminders": [
                        [
                            "id": "rec-rem-1",
                            "title": "Sample Reminder",
                            "list": "Reminders",
                            "completed": false,
                        ]
                    ]
                ])
        case .remindersCreate:
            replyJSON(request.reqID, status: .ok, object: ["id": "rec-rem-new"])
        case .contactsSearch:
            replyJSON(
                request.reqID,
                status: .ok,
                object: [
                    "contacts": [
                        [
                            "id": "rec-contact-1",
                            "name": "Ada Lovelace",
                            "company": "Analytical Engines",
                            "emails": ["ada@example.com"],
                            "phones": [],
                        ]
                    ]
                ])
        case .translate:
            let params = Self.parseJSONObject(request.payload)
            let text = (params["text"] as? String) ?? ""
            let to = (params["to"] as? String) ?? "en"
            replyJSON(
                request.reqID,
                status: .ok,
                object: ["text": "[\(to)] \(text)", "detectedFrom": "en"])
        case .defineWord:
            let params = Self.parseJSONObject(request.payload)
            let word = (params["word"] as? String) ?? ""
            replyJSON(
                request.reqID,
                status: .ok,
                object: ["definition": word.isEmpty ? NSNull() : "Recorded definition of \(word)"])
        }
    }

    // MARK: Live handlers

    private func handleFrontApp(_ request: PluginHostCallRequest) {
        if let app = frontAppProvider() {
            replyJSON(
                request.reqID,
                status: .ok,
                object: ["app": ["id": app.id, "name": app.name, "pid": Int(app.pid)]])
        } else {
            replyJSON(request.reqID, status: .ok, object: ["app": NSNull()])
        }
    }

    private func handleFrontTab(_ request: PluginHostCallRequest) {
        guard let reader = appObjectReader, let front = frontAppProvider(),
            let route = Self.browserRoute(for: front.id)
        else {
            replyJSON(request.reqID, status: .ok, object: ["tab": NSNull()])
            return
        }
        let frontObj = FrontApp(pid: front.pid, name: front.name, bundleID: front.id)
        reader.readFrontTab(route: route, front: frontObj) { [weak self] result in
            guard let self else { return }
            switch result {
            case .tab(let item, _):
                self.replyJSON(
                    request.reqID,
                    status: .ok,
                    object: [
                        "tab": [
                            "id": "\(item.bundleID)/active",
                            "title": item.title,
                            "url": item.url,
                            "browser": front.name,
                            "active": true,
                        ]
                    ])
            case .denied:
                self.replyRaw(request.reqID, status: .denied, payload: "{}")
            default:
                self.replyJSON(request.reqID, status: .ok, object: ["tab": NSNull()])
            }
        }
    }

    private func handleFileSelection(_ request: PluginHostCallRequest) {
        guard let reader = appObjectReader else {
            replyJSON(request.reqID, status: .ok, object: ["paths": []])
            return
        }
        let front = frontAppProvider().map { FrontApp(pid: $0.pid, name: $0.name, bundleID: $0.id) }
        reader.readSelection(route: "finder", front: front) { [weak self] result in
            guard let self else { return }
            switch result {
            case .items(let items, _, _):
                self.replyJSON(request.reqID, status: .ok, object: ["paths": items.map(\.path)])
            case .denied:
                self.replyRaw(request.reqID, status: .denied, payload: "{}")
            default:
                self.replyJSON(request.reqID, status: .ok, object: ["paths": []])
            }
        }
    }

    private func handleClipboardImage(_ request: PluginHostCallRequest) {
        let pb = pasteboard
        // A copy marked as a password or as temporary stays out of clipboard history, so a plugin
        // gets no handle to it either. Flash's own marker is dropped first: Flash puts it on the
        // user's own copy when it writes that copy back after a paste, so alone it does not make
        // the copy private, and the check names only the first marker it finds.
        let itemTypes = (pb.pasteboardItems ?? []).map { item in
            item.types.map(\.rawValue).filter { $0 != ClipMarkers.own }
        }
        if ClipMarkers.skipReason(itemTypes) != nil {
            replyJSON(request.reqID, status: .ok, object: ["path": NSNull()])
            return
        }
        let pngData: Data?
        if let rawPNG = pb.data(forType: .png) {
            pngData = rawPNG
        } else if let rawTIFF = pb.data(forType: .tiff),
            let rep = NSBitmapImageRep(data: rawTIFF)
        {
            pngData = rep.representation(using: .png, properties: [:])
        } else {
            pngData = nil
        }
        guard let pngData, !pngData.isEmpty else {
            replyJSON(request.reqID, status: .ok, object: ["path": NSNull()])
            return
        }
        cleanupTempFiles()
        let url = FileManager.default.temporaryDirectory.appendingPathComponent(
            "flash-plugin-clip-\(request.reqID)-\(UUID().uuidString).png")
        let path = url.path(percentEncoded: false)
        guard Self.writeOwnerOnlyFile(pngData, path: path) else {
            replyRaw(request.reqID, status: .error, payload: "{}")
            return
        }
        tempClipboardFiles.append(url)
        replyJSON(request.reqID, status: .ok, object: ["path": path])
    }

    /// Creates a new file readable by its owner only. The mode is set by `open` itself, so there is
    /// no moment in which the image sits on disk with wider permissions, and `O_EXCL` refuses a file
    /// or link someone placed at the path first.
    static func writeOwnerOnlyFile(_ data: Data, path: String) -> Bool {
        let fd = path.withCString { Darwin.open($0, O_WRONLY | O_CREAT | O_EXCL | O_NOFOLLOW | O_CLOEXEC, 0o600) }
        guard fd >= 0 else { return false }
        let handle = FileHandle(fileDescriptor: fd, closeOnDealloc: true)
        do {
            try handle.write(contentsOf: data)
            try handle.close()
            return true
        } catch {
            _ = path.withCString { Darwin.unlink($0) }
            return false
        }
    }

    private func handleBrowserTabs(_ request: PluginHostCallRequest) {
        guard let reader = appObjectReader else {
            replyJSON(request.reqID, status: .ok, object: ["tabs": []])
            return
        }
        var replied = false
        _ = reader.readTabs { [weak self] update in
            guard let self, update.isFinal, !replied else { return }
            replied = true
            let tabs: [[String: Any]] = update.keptTabs.map { tab in
                [
                    "id": tab.stableID,
                    "title": tab.title,
                    "url": tab.url,
                    "browser": tab.app,
                    "active": tab.isActive,
                ]
            }
            self.replyJSON(request.reqID, status: .ok, object: ["tabs": tabs])
        }
    }

    private func handleBrowserBookmarks(_ request: PluginHostCallRequest) {
        let params = Self.parseJSONObject(request.payload)
        let needle = ((params["query"] as? String) ?? "").trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
        let limit = min(max((params["limit"] as? Int) ?? 50, 1), 100)
        let plistURL = SafariBookmarks.plistURL(home: FileManager.default.homeDirectoryForCurrentUser)
        DispatchQueue.global(qos: .userInitiated).async { [weak self] in
            let read = SafariBookmarks.read(at: plistURL)
            var items: [[String: Any]] = []
            for record in read.records {
                if !needle.isEmpty,
                    !record.title.lowercased().contains(needle),
                    !record.url.lowercased().contains(needle)
                {
                    continue
                }
                var entry: [String: Any] = [
                    "title": record.title,
                    "url": record.url,
                    "browser": "Safari",
                ]
                if !record.folder.isEmpty {
                    entry["folder"] = record.folder
                }
                items.append(entry)
                if items.count >= limit {
                    break
                }
            }
            Task { @MainActor [weak self] in
                self?.replyJSON(request.reqID, status: .ok, object: ["bookmarks": items])
            }
        }
    }

    private func handleWindowsList(_ request: PluginHostCallRequest) {
        guard windowAccess.isTrusted() else {
            replyRaw(request.reqID, status: .denied, payload: "{}")
            return
        }
        let ownPID = ProcessInfo.processInfo.processIdentifier
        let frontPID = frontAppProvider()?.pid ?? 0
        let apps: [(pid: pid_t, name: String, bundleID: String)] = NSWorkspace.shared.runningApplications
            .filter { $0.activationPolicy == .regular && $0.processIdentifier != ownPID }
            .map {
                (
                    pid: $0.processIdentifier,
                    name: $0.localizedName ?? "",
                    bundleID: $0.bundleIdentifier ?? ""
                )
            }
        let access = self.windowAccess
        SystemWindowAccess.sharedQueue.async { [weak self] in
            var listed: [[String: Any]] = []
            var handles: [String: WindowHandle] = [:]
            for app in apps {
                guard case .success(let windows) = access.listWindows(of: app.pid, timeout: 0.5) else { continue }
                for (idx, win) in windows.enumerated() {
                    let token = access.token(for: win.handle)
                    let id = "\(app.pid):\(token)"
                    handles[id] = win.handle
                    listed.append([
                        "id": id,
                        "title": win.title,
                        "appName": app.name,
                        "appId": app.bundleID,
                        "pid": Int(app.pid),
                        "focused": app.pid == frontPID && idx == 0 && !win.isMinimized,
                        "minimized": win.isMinimized,
                    ])
                    if listed.count >= 200 { break }
                }
                if listed.count >= 200 { break }
            }
            Task { @MainActor [weak self] in
                guard let self else { return }
                self.cachedWindows = handles
                self.replyJSON(request.reqID, status: .ok, object: ["windows": listed])
            }
        }
    }

    private func handleWindowsPlace(_ request: PluginHostCallRequest) {
        guard windowAccess.isTrusted() else {
            replyRaw(request.reqID, status: .denied, payload: "{}")
            return
        }
        let params = Self.parseJSONObject(request.payload)
        guard let id = params["id"] as? String,
            let placement = params["placement"] as? String,
            let commandID = Self.windowCommandID(for: placement),
            let mover = windowMover
        else {
            replyRaw(request.reqID, status: .error, payload: "{}")
            return
        }
        if let handle = cachedWindows[id] {
            _ = NSRunningApplication(processIdentifier: handle.pid)?.activate()
            let access = self.windowAccess
            SystemWindowAccess.sharedQueue.async { [weak self, weak mover] in
                _ = access.raiseWindow(handle, unminimize: true, timeout: 0.5)
                Task { @MainActor in
                    mover?.place(
                        commandID, origin: .panel,
                        completion: { outcome in
                            let status: PluginHostReplyStatus =
                                switch outcome {
                                case .placed, .unchanged: .ok
                                case .missingAccessibility: .denied
                                default: .error
                                }
                            self?.replyRaw(request.reqID, status: status, payload: "{}")
                        })
                }
            }
        } else {
            mover.place(
                commandID, origin: .panel,
                completion: { [weak self] outcome in
                    let status: PluginHostReplyStatus =
                        switch outcome {
                        case .placed, .unchanged: .ok
                        case .missingAccessibility: .denied
                        default: .error
                        }
                    self?.replyRaw(request.reqID, status: status, payload: "{}")
                })
        }
    }

    private func handleWindowsFocus(_ request: PluginHostCallRequest) {
        guard windowAccess.isTrusted() else {
            replyRaw(request.reqID, status: .denied, payload: "{}")
            return
        }
        let params = Self.parseJSONObject(request.payload)
        guard let id = params["id"] as? String, let handle = cachedWindows[id] else {
            replyRaw(request.reqID, status: .unavailable, payload: "{}")
            return
        }
        _ = NSRunningApplication(processIdentifier: handle.pid)?.activate()
        let access = self.windowAccess
        SystemWindowAccess.sharedQueue.async { [weak self] in
            let res = access.raiseWindow(handle, unminimize: true, timeout: 0.5)
            Task { @MainActor [weak self] in
                switch res {
                case .success:
                    self?.replyRaw(request.reqID, status: .ok, payload: "{}")
                case .failure(.apiDisabled):
                    self?.replyRaw(request.reqID, status: .denied, payload: "{}")
                default:
                    self?.replyRaw(request.reqID, status: .unavailable, payload: "{}")
                }
            }
        }
    }

    private func handleNowPlayingGet(_ request: PluginHostCallRequest) {
        guard let reader = appObjectReader else {
            replyJSON(request.reqID, status: .ok, object: ["playing": NSNull()])
            return
        }
        reader.readPlayers { [weak self] result in
            guard let self else { return }
            switch result {
            case .tracks(let tracks, _):
                if let track = tracks.first(where: { $0.isPlaying }) ?? tracks.first {
                    self.replyJSON(
                        request.reqID,
                        status: .ok,
                        object: [
                            "playing": [
                                "title": track.title,
                                "artist": track.artist,
                                "album": track.album,
                                "appName": track.appName,
                                "isPlaying": track.isPlaying,
                            ]
                        ])
                } else {
                    self.replyJSON(request.reqID, status: .ok, object: ["playing": NSNull()])
                }
            case .denied:
                self.replyRaw(request.reqID, status: .denied, payload: "{}")
            default:
                self.replyJSON(request.reqID, status: .ok, object: ["playing": NSNull()])
            }
        }
    }

    private func handleNowPlayingCommand(_ request: PluginHostCallRequest) {
        let params = Self.parseJSONObject(request.payload)
        guard let cmd = params["command"] as? String,
            let mediaName = Self.mediaCommandName(for: cmd)
        else {
            replyRaw(request.reqID, status: .error, payload: "{}")
            return
        }
        guard let mediaKeys else {
            replyRaw(request.reqID, status: .unavailable, payload: "{}")
            return
        }
        let err = mediaKeys.post(commandName: mediaName)
        replyRaw(request.reqID, status: err == nil ? .ok : .error, payload: "{}")
    }

    private func handleAudioList(_ request: PluginHostCallRequest) {
        guard let audioDevices else {
            replyJSON(request.reqID, status: .ok, object: ["devices": []])
            return
        }
        DispatchQueue.global(qos: .userInitiated).async { [weak self] in
            let records = audioDevices.listDevices()
            var devices: [[String: Any]] = []
            for rec in records {
                if rec.directions.contains(.output) {
                    devices.append([
                        "id": rec.uid,
                        "name": rec.name,
                        "kind": "output",
                        "isDefault": rec.flags.contains(.defaultOutput),
                    ])
                }
                if rec.directions.contains(.input) {
                    devices.append([
                        "id": rec.uid,
                        "name": rec.name,
                        "kind": "input",
                        "isDefault": rec.flags.contains(.defaultInput),
                    ])
                }
            }
            Task { @MainActor [weak self] in
                self?.replyJSON(request.reqID, status: .ok, object: ["devices": devices])
            }
        }
    }

    private func handleAudioSet(_ request: PluginHostCallRequest) {
        guard let audioDevices else {
            replyRaw(request.reqID, status: .unavailable, payload: "{}")
            return
        }
        let params = Self.parseJSONObject(request.payload)
        guard let id = params["id"] as? String, let kind = params["kind"] as? String else {
            replyRaw(request.reqID, status: .error, payload: "{}")
            return
        }
        DispatchQueue.global(qos: .userInitiated).async { [weak self] in
            let err = audioDevices.setDefault(direction: kind, uid: id, name: id)
            Task { @MainActor [weak self] in
                self?.replyRaw(request.reqID, status: err == nil ? .ok : .error, payload: "{}")
            }
        }
    }

    private func handleFilesPick(_ request: PluginHostCallRequest) {
        if let overridePaths = PluginFileSaver.pickFilesOverride() {
            replyJSON(request.reqID, status: .ok, object: ["cancelled": false, "paths": overridePaths])
            return
        }
        let params = Self.parseJSONObject(request.payload)
        let multiple = (params["multiple"] as? Bool) ?? false
        let directories = (params["directories"] as? Bool) ?? false
        let extensions = (params["extensions"] as? [String]) ?? []
        let prompt = params["prompt"] as? String

        let panel = NSOpenPanel()
        panel.canChooseFiles = true
        panel.canChooseDirectories = directories
        panel.allowsMultipleSelection = multiple
        if let prompt, !prompt.isEmpty {
            panel.message = prompt
        }
        let types = extensions.compactMap { UTType(filenameExtension: $0) }
        if !types.isEmpty {
            panel.allowedContentTypes = types
        }
        PluginFileSaver.isDialogOpen = true
        let finish: @MainActor (NSApplication.ModalResponse) -> Void = { [weak self] response in
            PluginFileSaver.isDialogOpen = false
            guard let self else { return }
            if response == .OK {
                let paths = panel.urls.map { $0.path(percentEncoded: false) }
                self.replyJSON(request.reqID, status: .ok, object: ["cancelled": false, "paths": paths])
            } else {
                self.replyJSON(request.reqID, status: .ok, object: ["cancelled": true, "paths": []])
            }
        }
        if let window = panelWindowProvider() {
            panel.beginSheetModal(for: window) { response in
                MainActor.assumeIsolated { finish(response) }
            }
        } else {
            finish(panel.runModal())
        }
    }

    private func handleFilesTrash(_ request: PluginHostCallRequest) {
        let params = Self.parseJSONObject(request.payload)
        guard let path = params["path"] as? String, !path.isEmpty else {
            replyRaw(request.reqID, status: .error, payload: "{}")
            return
        }
        let url = URL(fileURLWithPath: path)
        NSWorkspace.shared.recycle([url]) { [weak self] _, error in
            let ok = error == nil
            Task { @MainActor [weak self] in
                self?.replyRaw(request.reqID, status: ok ? .ok : .error, payload: "{}")
            }
        }
    }

    private func handleAppsOpenWith(_ request: PluginHostCallRequest) {
        let params = Self.parseJSONObject(request.payload)
        guard let target = params["target"] as? String, !target.isEmpty,
            let appID = params["appId"] as? String, !appID.isEmpty
        else {
            replyRaw(request.reqID, status: .error, payload: "{}")
            return
        }
        guard let resolvedAppURL = Self.applicationBundleURL(for: appID) else {
            replyRaw(request.reqID, status: .unavailable, payload: "{}")
            return
        }
        let targetURL: URL? = target.hasPrefix("https://") ? URL(string: target) : URL(fileURLWithPath: target)
        guard let resolvedTargetURL = targetURL else {
            replyRaw(request.reqID, status: .error, payload: "{}")
            return
        }
        let config = NSWorkspace.OpenConfiguration()
        config.activates = true
        NSWorkspace.shared.open([resolvedTargetURL], withApplicationAt: resolvedAppURL, configuration: config) {
            [weak self] _, error in
            let ok = error == nil
            Task { @MainActor [weak self] in
                self?.replyRaw(request.reqID, status: ok ? .ok : .error, payload: "{}")
            }
        }
    }

    /// The app a plugin may hand a target to: a bundle identifier Launch Services knows, or an
    /// absolute path to an existing `.app` bundle. Anything else, a plain executable included, is
    /// refused, because opening a target "with" a bare binary starts that binary.
    static func applicationBundleURL(for appID: String) -> URL? {
        let candidate: URL?
        if appID.hasPrefix("/") {
            candidate = URL(fileURLWithPath: appID).resolvingSymlinksInPath()
        } else {
            candidate = NSWorkspace.shared.urlForApplication(withBundleIdentifier: appID)
        }
        guard let url = candidate, url.isFileURL, url.pathExtension.lowercased() == "app",
            let values = try? url.resourceValues(forKeys: [.isDirectoryKey, .isApplicationKey]),
            values.isDirectory == true, values.isApplication == true,
            let bundle = Bundle(url: url), let bundleID = bundle.bundleIdentifier, !bundleID.isEmpty
        else {
            return nil
        }
        return url
    }

    private func handleNotifySend(_ request: PluginHostCallRequest) {
        let params = Self.parseJSONObject(request.payload)
        guard let title = params["title"] as? String, !title.isEmpty else {
            replyRaw(request.reqID, status: .error, payload: "{}")
            return
        }
        let body = (params["body"] as? String) ?? ""
        notifier?.notifyNow(
            identifier: "flash.plugin.\(request.pluginID).\(request.reqID)",
            title: title,
            body: body)
        replyRaw(request.reqID, status: .ok, payload: "{}")
    }

    // MARK: Helpers

    func replyJSON(_ reqID: UInt64, status: PluginHostReplyStatus, object: [String: Any]) {
        guard let data = try? JSONSerialization.data(withJSONObject: object),
            let text = String(data: data, encoding: .utf8)
        else {
            replyRaw(reqID, status: .error, payload: "{}")
            return
        }
        replyRaw(reqID, status: status, payload: text)
    }

    func replyRaw(_ reqID: UInt64, status: PluginHostReplyStatus, payload: String) {
        do {
            try core.replyPluginHostCall(reqID: reqID, status: status, payload: payload)
        } catch {
            log.write(.warn, "plugin host reply failed status=\(status.rawValue) kind=\(error.kind)")
        }
    }

    static func parseJSONObject(_ raw: String) -> [String: Any] {
        guard let data = raw.data(using: .utf8),
            let obj = try? JSONSerialization.jsonObject(with: data) as? [String: Any]
        else {
            return [:]
        }
        return obj
    }

    private static func browserRoute(for bundleID: String) -> String? {
        switch bundleID {
        case "com.apple.Safari", "com.apple.SafariTechnologyPreview":
            return "safari"
        case "com.google.Chrome", "com.brave.Browser", "com.microsoft.edgemac",
            "company.thebrowser.Browser", "com.vivaldi.Vivaldi", "com.operasoftware.Opera":
            return "chromium"
        default:
            return nil
        }
    }

    private static func windowCommandID(for placement: String) -> String? {
        switch placement {
        case "leftHalf": return "left-half"
        case "rightHalf": return "right-half"
        case "topHalf": return "top-half"
        case "bottomHalf": return "bottom-half"
        case "maximize": return "maximize"
        case "center": return "center"
        case "firstThird": return "first-third"
        case "centerThird": return "center-third"
        case "lastThird": return "last-third"
        default: return nil
        }
    }

    private static func mediaCommandName(for command: String) -> String? {
        switch command {
        case "playPause": return "play_pause"
        case "next": return "next_track"
        case "previous": return "previous_track"
        default: return nil
        }
    }
}
