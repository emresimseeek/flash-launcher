import AppKit
import CoreGraphics
import Foundation

/// Immutable snapshot of one regular running application captured on the main thread.
public struct RunningAppSnapshot: Sendable, Equatable {
    public let pid: pid_t
    public let bundleID: String
    public let localizedName: String
    public let bundleURL: URL?
    public let isHidden: Bool

    public init(
        pid: pid_t,
        bundleID: String,
        localizedName: String,
        bundleURL: URL?,
        isHidden: Bool
    ) {
        self.pid = pid
        self.bundleID = bundleID
        self.localizedName = localizedName
        self.bundleURL = bundleURL
        self.isHidden = isHidden
    }
}

/// Reads on-screen window owner PIDs in front-to-back order without reading window titles.
public protocol OnScreenOrderProvider: Sendable {
    /// Returns owner PIDs of on-screen layer-0 windows ordered front to back.
    func onScreenPIDs() -> [pid_t]
}

/// Live `OnScreenOrderProvider` backed by `CGWindowListCopyWindowInfo`.
/// Reads only `kCGWindowOwnerPID` and `kCGWindowLayer`, never `kCGWindowName`.
public struct SystemOnScreenOrderProvider: OnScreenOrderProvider {
    public init() {}

    public func onScreenPIDs() -> [pid_t] {
        let options: CGWindowListOption = [.optionOnScreenOnly, .excludeDesktopElements]
        guard let list = CGWindowListCopyWindowInfo(options, kCGNullWindowID) as? [[CFString: Any]] else {
            return []
        }
        var pids: [pid_t] = []
        var seen: Set<pid_t> = []
        for entry in list {
            guard let layer = entry[kCGWindowLayer] as? Int, layer == 0,
                let pidNum = entry[kCGWindowOwnerPID] as? Int32
            else {
                continue
            }
            let pid = pid_t(pidNum)
            if seen.insert(pid).inserted {
                pids.append(pid)
            }
        }
        return pids
    }
}

/// Named fallback order provider that makes no CoreGraphics call, falling back to
/// `NSWorkspace.runningApplications` order with the front app first.
public struct FallbackOnScreenOrderProvider: OnScreenOrderProvider {
    public init() {}

    public func onScreenPIDs() -> [pid_t] {
        []
    }
}

/// Pure front-to-back ranking of regular running applications.
public enum WindowOrder {
    /// Ranks `apps` with `frontPID` first, then apps with on-screen windows in `onScreenPIDs`
    /// order, then remaining apps (hidden, all minimized, or off-desktop) in their original
    /// `runningApplications` order.
    public static func rank(
        apps: [RunningAppSnapshot],
        onScreenPIDs: [pid_t],
        frontPID: pid_t
    ) -> [RunningAppSnapshot] {
        var screenRank: [pid_t: Int] = [:]
        for (idx, pid) in onScreenPIDs.enumerated() where screenRank[pid] == nil {
            screenRank[pid] = idx
        }
        return apps.enumerated().sorted { lhs, rhs in
            let lFront = lhs.element.pid == frontPID
            let rFront = rhs.element.pid == frontPID
            if lFront != rFront { return lFront }
            let lRank = screenRank[lhs.element.pid]
            let rRank = screenRank[rhs.element.pid]
            switch (lRank, rRank) {
            case (let l?, let r?):
                return l < r
            case (_?, nil):
                return true
            case (nil, _?):
                return false
            case (nil, nil):
                return lhs.offset < rhs.offset
            }
        }.map(\.element)
    }

    /// Cuts `text` to at most `maxBytes` UTF-8 bytes at a valid Swift `Character` boundary.
    public static func truncateUTF8(_ text: String, maxBytes: Int) -> String {
        guard text.utf8.count > maxBytes else { return text }
        var bytes = 0
        var end = text.startIndex
        for idx in text.indices {
            let next = text.index(after: idx)
            let charBytes = text[idx..<next].utf8.count
            if bytes + charBytes > maxBytes {
                break
            }
            bytes += charBytes
            end = next
        }
        return String(text[..<end])
    }
}
