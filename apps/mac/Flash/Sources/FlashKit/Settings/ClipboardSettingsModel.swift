import FlashCore
import Foundation
import Observation

/// One app whose copies are never recorded.
public struct IgnoredApp: Equatable, Identifiable, Sendable {
    public var id: String { bundleID }
    public let bundleID: String
    /// The app's name, or nil when it is not installed (the id is shown alone).
    public let name: String?
}

/// The Clipboard page: the history state, Clear, and the ignored apps.
@MainActor
@Observable
public final class ClipboardSettingsModel {
    public static let markerNote = "Copies marked as passwords or temporary by other apps are never recorded."
    public static let clearQuestion = "Delete all unpinned clips? This cannot be undone."
    public static let clearPinnedNote = "Pinned clips stay."
    public static let copyFallbackNote =
        "Copy the selection when an app does not share it. The copy may appear in other clipboard histories, such as Spotlight's, and on your other Apple devices through Universal Clipboard."
    public static let textInImagesNote = "More in the Store"
    /// The bridge refuses longer ids.
    public static let maxIDBytes = CoreLimits.clipMaxIdBytes

    @ObservationIgnored private var core: CoreClient
    @ObservationIgnored private let appName: @MainActor (String) -> String?
    @ObservationIgnored public var onOpenPasteboardPane: (@MainActor () -> Void)?
    /// Picks an app bundle and returns its bundle id; nil when the user cancelled.
    @ObservationIgnored public var pickApp: (@MainActor () -> String?)?
    /// Clear removed clips: copies of the latest clip kept elsewhere follow.
    @ObservationIgnored public var onClipHistoryRemoved: (@MainActor (ClipHistoryRemoval) -> Void)?

    public var ignored: [IgnoredApp] = []
    public var state: PasteboardAccessState = .recording
    public var isAskingToClear = false
    public var clearedText: String?
    public var copyFallback = false
    public var textInImages = false
    public var error: String?

    public init(core: CoreClient, appName: @escaping @MainActor (String) -> String? = { _ in nil }) {
        self.core = core
        self.appName = appName
        reload()
    }

    public func detach() { core = UnavailableCore() }

    /// `[clipboard]` or `[text]` changed (a write here or a hand edit): read them again.
    public func reload() {
        let fragment = (try? core.setting("clipboard.ignored_apps")) ?? "[]"
        ignored = (TomlList.decode(fragment) ?? []).map { IgnoredApp(bundleID: $0, name: appName($0)) }
        let fallbackRaw = (try? core.setting("text.copy_fallback")) ?? "false"
        copyFallback = fallbackRaw.trimmingCharacters(in: .whitespacesAndNewlines) == "true"
        let ocrRaw = (try? core.setting("text_in_images.enabled")) ?? "false"
        textInImages = ocrRaw.trimmingCharacters(in: .whitespacesAndNewlines) == "true"
    }

    public func setTextInImages(_ enabled: Bool) {
        do {
            try core.setSetting("text_in_images.enabled", enabled ? "true" : "false")
            textInImages = enabled
            error = nil
        } catch {
            self.error = error.message
        }
    }

    public func setCopyFallback(_ enabled: Bool) {
        do {
            try core.setSetting("text.copy_fallback", enabled ? "true" : "false")
            copyFallback = enabled
            error = nil
        } catch {
            self.error = error.message
        }
    }

    /// The right side of the status row.
    public var statusText: String {
        switch state {
        case .recording: return "On"
        case .countsOnly: return "Paused: macOS asks before Flash may read the clipboard"
        case .stopped: return "Off: Flash may not read the clipboard"
        case .relaunchNeeded: return StatusText.clipboardRelaunch
        case .watchersOff: return "Off: --watchers off"
        }
    }

    /// Whether the row offers the pane and the "quit and reopen" line.
    public var offersPane: Bool { state.offersPane }

    public func add(_ bundleID: String) {
        let id = bundleID.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !id.isEmpty, id.utf8.count <= Self.maxIDBytes else {
            error = "That app has no usable bundle id"
            return
        }
        guard !ignored.contains(where: { $0.bundleID.lowercased() == id.lowercased() }) else { return }
        write(ignored.map(\.bundleID) + [id])
    }

    public func addFromPicker() {
        guard let id = pickApp?() else { return }
        add(id)
    }

    public func remove(_ bundleID: String) {
        write(ignored.map(\.bundleID).filter { $0 != bundleID })
    }

    private func write(_ ids: [String]) {
        do {
            try core.setSetting("clipboard.ignored_apps", TomlList.encode(ids))
            error = nil
            reload()
        } catch {
            self.error = error.message
        }
    }

    public func confirmClear() {
        isAskingToClear = false
        do {
            let removed = try core.clearClips(.unpinned)
            clearedText = removed == 1 ? "Deleted 1 clip" : "Deleted \(removed) clips"
            // A Clear that removed nothing (no clips, or pinned ones only) leaves the latest clip in history.
            if removed > 0 {
                onClipHistoryRemoved?(.many)
            }
        } catch {
            self.error = error.message
        }
    }
}
