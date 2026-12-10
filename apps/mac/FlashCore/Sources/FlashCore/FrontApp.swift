import CFlash
import Foundation

/// Flags describing one file-selection item (`FLASH_FILE_SELECTION_FLAG_*`).
public struct FileSelectionFlags: OptionSet, Sendable, Equatable {
    public let rawValue: UInt32

    public init(rawValue: UInt32) {
        self.rawValue = rawValue
    }

    public static let dir = FileSelectionFlags(rawValue: UInt32(FLASH_FILE_SELECTION_FLAG_DIR))
    public static let package = FileSelectionFlags(rawValue: UInt32(FLASH_FILE_SELECTION_FLAG_PACKAGE))
    public static let currentFolder = FileSelectionFlags(rawValue: UInt32(FLASH_FILE_SELECTION_FLAG_CURRENT_FOLDER))
}

/// One selected file or folder passed to `Core.setFileSelection(_:)`.
public struct FileSelectionRecord: Sendable, Equatable {
    public let path: String
    public let flags: FileSelectionFlags

    public init(path: String, flags: FileSelectionFlags = []) {
        self.path = path
        self.flags = flags
    }
}

/// Flags describing the active browser tab (`FLASH_TAB_FLAG_*`).
public struct TabFlags: OptionSet, Sendable, Equatable {
    public let rawValue: UInt32

    public init(rawValue: UInt32) {
        self.rawValue = rawValue
    }

    public static let canReadingList = TabFlags(rawValue: UInt32(FLASH_TAB_FLAG_CAN_READING_LIST))
}

/// Active browser tab passed to `Core.setFrontTab(_:)`.
public struct TabRecord: Sendable, Equatable {
    public let title: String
    public let url: String
    public let iconKey: String
    public let flags: TabFlags

    public init(title: String, url: String, iconKey: String = "", flags: TabFlags = []) {
        self.title = title
        self.url = url
        self.iconKey = iconKey
        self.flags = flags
    }
}

/// Flags describing one now-playing track (`FLASH_TRACK_FLAG_*`).
public struct TrackFlags: OptionSet, Sendable, Equatable {
    public let rawValue: UInt32

    public init(rawValue: UInt32) {
        self.rawValue = rawValue
    }

    public static let playing = TrackFlags(rawValue: UInt32(FLASH_TRACK_FLAG_PLAYING))
    public static let canFavorite = TrackFlags(rawValue: UInt32(FLASH_TRACK_FLAG_CAN_FAVORITE))
    public static let favorited = TrackFlags(rawValue: UInt32(FLASH_TRACK_FLAG_FAVORITED))
}

/// One playing or paused track passed to `Core.setNowPlaying(_:)`.
public struct TrackRecord: Sendable, Equatable {
    public let token: String
    public let title: String
    public let artist: String
    public let album: String
    public let appName: String
    public let iconKey: String
    public let flags: TrackFlags

    public init(
        token: String,
        title: String,
        artist: String = "",
        album: String = "",
        appName: String,
        iconKey: String = "",
        flags: TrackFlags = []
    ) {
        self.token = token
        self.title = title
        self.artist = artist
        self.album = album
        self.appName = appName
        self.iconKey = iconKey
        self.flags = flags
    }
}

extension Core {
    /// Reports the frontmost application's bundle identifier to the core (RAM only, never logged).
    /// Passing an empty string clears the held front-app kind.
    public func setFrontApp(_ id: String) throws(FlashError) {
        if id.isEmpty {
            try check { flash_front_app_set(handle, nil, 0, $0) }
            return
        }
        try id.withCString { cstr throws(FlashError) in
            let len = id.utf8.count
            let ptr = UnsafeRawPointer(cstr).assumingMemoryBound(to: UInt8.self)
            try check { flash_front_app_set(handle, ptr, len, $0) }
        }
    }

    /// Replaces the RAM-only file-selection snapshot used by `.fileSelection` searches.
    /// Passing an empty array clears the selection.
    public func setFileSelection(_ records: [FileSelectionRecord]) throws(FlashError) {
        if records.isEmpty {
            try check { flash_file_selection_set(handle, nil, 0, 0, $0) }
            return
        }
        var packer = TextPacker()
        var spans: [(TextPacker.Span, UInt32)] = []
        spans.reserveCapacity(records.count)
        for rec in records {
            spans.append((packer.append(rec.path), rec.flags.rawValue))
        }
        try packer.withBytes { buf throws(FlashError) in
            var raw: [FlashFileSelectionRecord] = []
            raw.reserveCapacity(spans.count)
            for (path, flags) in spans {
                raw.append(
                    FlashFileSelectionRecord(
                        path: TextPacker.slice(path, in: buf),
                        flags: flags
                    )
                )
            }
            try raw.withUnsafeBufferPointer { recBuf throws(FlashError) in
                try check {
                    flash_file_selection_set(
                        handle,
                        recBuf.baseAddress,
                        recBuf.count,
                        MemoryLayout<FlashFileSelectionRecord>.stride,
                        $0
                    )
                }
            }
        }
    }

    /// Replaces the RAM-only active browser tab snapshot used by `.frontTab` searches.
    /// Passing `nil` clears the held tab.
    public func setFrontTab(_ tab: TabRecord?) throws(FlashError) {
        guard let tab else {
            try check { flash_front_tab_set(handle, nil, 0, $0) }
            return
        }
        var packer = TextPacker()
        let titleSpan = packer.append(tab.title)
        let urlSpan = packer.append(tab.url)
        let iconSpan = packer.append(tab.iconKey)
        try packer.withBytes { buf throws(FlashError) in
            var raw = FlashTabRecord(
                title: TextPacker.slice(titleSpan, in: buf),
                url: TextPacker.slice(urlSpan, in: buf),
                icon_key: TextPacker.slice(iconSpan, in: buf),
                flags: tab.flags.rawValue
            )
            try check {
                flash_front_tab_set(
                    handle,
                    &raw,
                    MemoryLayout<FlashTabRecord>.stride,
                    $0
                )
            }
        }
    }

    /// Replaces the RAM-only now-playing tracks snapshot used by `.nowPlaying` searches.
    /// Passing an empty array clears the list.
    public func setNowPlaying(_ records: [TrackRecord]) throws(FlashError) {
        if records.isEmpty {
            try check { flash_now_playing_set(handle, nil, 0, 0, $0) }
            return
        }
        var packer = TextPacker()
        struct PackedTrack {
            let token: TextPacker.Span
            let title: TextPacker.Span
            let artist: TextPacker.Span
            let album: TextPacker.Span
            let appName: TextPacker.Span
            let iconKey: TextPacker.Span
            let flags: UInt32
        }
        var spans: [PackedTrack] = []
        spans.reserveCapacity(records.count)
        for rec in records {
            spans.append(
                PackedTrack(
                    token: packer.append(rec.token),
                    title: packer.append(rec.title),
                    artist: packer.append(rec.artist),
                    album: packer.append(rec.album),
                    appName: packer.append(rec.appName),
                    iconKey: packer.append(rec.iconKey),
                    flags: rec.flags.rawValue
                )
            )
        }
        try packer.withBytes { buf throws(FlashError) in
            var raw: [FlashTrackRecord] = []
            raw.reserveCapacity(spans.count)
            for s in spans {
                raw.append(
                    FlashTrackRecord(
                        token: TextPacker.slice(s.token, in: buf),
                        title: TextPacker.slice(s.title, in: buf),
                        artist: TextPacker.slice(s.artist, in: buf),
                        album: TextPacker.slice(s.album, in: buf),
                        app_name: TextPacker.slice(s.appName, in: buf),
                        icon_key: TextPacker.slice(s.iconKey, in: buf),
                        flags: s.flags
                    )
                )
            }
            try raw.withUnsafeBufferPointer { recBuf throws(FlashError) in
                try check {
                    flash_now_playing_set(
                        handle,
                        recBuf.baseAddress,
                        recBuf.count,
                        MemoryLayout<FlashTrackRecord>.stride,
                        $0
                    )
                }
            }
        }
    }
}
