import CFlash
import Foundation

/// One section or item kind of a plugin trust review sheet; same numbers as `FlashReviewPart`.
public enum ReviewPart: UInt32, Sendable, Equatable {
    case title = 1
    case id = 2
    case version = 3
    case author = 4
    case description = 5
    case keyword = 6
    case kind = 7
    case source = 8
    case size = 9
    case runsAs = 10
    case network = 11
    case folder = 12
    case setting = 13
    case script = 14
    case platforms = 15
    case note = 16
    case hash = 17
    case confirm = 18
    case menuBar = 19
    case input = 20
    case signIn = 21
    case measure = 22
}

/// One row of a plugin review sheet returned by `Core.reviewPlugin(folder:)`.
public struct PluginReviewItem: Sendable, Equatable {
    public let part: ReviewPart
    /// Newly added compared to the prior approval record.
    public let isAdded: Bool
    /// Removed compared to the prior approval record.
    public let isRemoved: Bool
    /// Changed compared to the prior approval record.
    public let isChanged: Bool
    /// Warning row that should be highlighted.
    public let isWarning: Bool
    public let label: String
    public let text: String

    public init(
        part: ReviewPart, isAdded: Bool = false, isRemoved: Bool = false, isChanged: Bool = false,
        isWarning: Bool = false, label: String = "", text: String
    ) {
        self.part = part
        self.isAdded = isAdded
        self.isRemoved = isRemoved
        self.isChanged = isChanged
        self.isWarning = isWarning
        self.label = label
        self.text = text
    }
}

/// Kind of a declared external plugin setting; same numbers as `FlashPluginSettingKind`.
public enum PluginSettingKind: UInt32, Sendable, Equatable {
    case text = 1
    case secret = 2
    case number = 3
    case toggle = 4
    case choice = 5
}

/// One declared setting of an installed external plugin, in manifest order.
public struct PluginSetting: Sendable, Equatable, Identifiable {
    public var id: String { key }
    public let kind: PluginSettingKind
    public let isRequired: Bool
    public let isStored: Bool
    public let isMissing: Bool
    public let isStoredInvalid: Bool
    public let isSecretProvided: Bool
    public var isSet: Bool { isStored || isSecretProvided }
    public let key: String
    public let title: String
    public let description: String
    public let placeholder: String
    /// Effective value as a TOML value fragment; always empty for `.secret`.
    public let value: String
    /// Default value as a TOML value fragment; always empty for `.secret`.
    public let defaultValue: String
    /// Allowed choice labels for `.choice` settings; empty for all other kinds.
    public let choices: [String]

    public init(
        kind: PluginSettingKind, isRequired: Bool = false, isStored: Bool = false,
        isMissing: Bool = false, isStoredInvalid: Bool = false, isSecretProvided: Bool = false,
        key: String, title: String, description: String = "", placeholder: String = "",
        value: String = "", defaultValue: String = "", choices: [String] = []
    ) {
        self.kind = kind
        self.isRequired = isRequired
        self.isStored = isStored
        self.isMissing = isMissing
        self.isStoredInvalid = isStoredInvalid
        self.isSecretProvided = isSecretProvided
        self.key = key
        self.title = title
        self.description = description
        self.placeholder = placeholder
        self.value = value
        self.defaultValue = defaultValue
        self.choices = choices
    }
}

/// One root entry exposed by an installed plugin or script folder (for hotkey / alias editing).
public struct PluginEntry: Sendable, Equatable, Identifiable {
    public var id: String { itemKey }
    public let itemKey: String
    public let title: String
    public let keyword: String
    public let subtitle: String

    public init(itemKey: String, title: String, keyword: String = "", subtitle: String = "") {
        self.itemKey = itemKey
        self.title = title
        self.keyword = keyword
        self.subtitle = subtitle
    }
}

extension Core {
    /// Inspects `folder` (local plugin, box plugin, or script folder), hashes its tree, and returns
    /// the review sheet rows including the `.hash` pin to pass back to `approvePlugin`.
    /// Blocks while hashing the folder, so never call on the main thread.
    public func reviewPlugin(folder: URL) throws(FlashError) -> [PluginReviewItem] {
        try reviewPlugin(folderPath: Self.normalizedFolderPath(folder))
    }

    /// Path-string overload of `reviewPlugin` for already-resolved core paths.
    public func reviewPlugin(folderPath: String) throws(FlashError) -> [PluginReviewItem] {
        var path = folderPath
        var block: UnsafeMutablePointer<FlashListHeader>?
        try path.withTypedUTF8 { (bytes) throws(FlashError) in
            try check { flash_plugin_review(handle, bytes.baseAddress, bytes.count, &block, $0) }
        }
        return try ListBlock.read(
            block, kind: FLASH_LIST_KIND_PLUGIN_REVIEW.rawValue,
            minimumRecordSize: MemoryLayout<FlashPluginReviewRecord>.size
        ) { (list) throws(FlashError) in
            var out: [PluginReviewItem] = []
            out.reserveCapacity(list.count)
            for index in 0..<list.count {
                let raw = list.record(index, as: FlashPluginReviewRecord.self)
                guard let part = ReviewPart(rawValue: raw.part) else { continue }
                out.append(
                    PluginReviewItem(
                        part: part,
                        isAdded: raw.flags & UInt32(FLASH_REVIEW_FLAG_ADDED) != 0,
                        isRemoved: raw.flags & UInt32(FLASH_REVIEW_FLAG_REMOVED) != 0,
                        isChanged: raw.flags & UInt32(FLASH_REVIEW_FLAG_CHANGED) != 0,
                        isWarning: raw.flags & UInt32(FLASH_REVIEW_FLAG_WARNING) != 0,
                        label: try list.text(raw.label),
                        text: try list.text(raw.text)))
            }
            return out
        }
    }

    /// Approves and installs (or updates/re-pins) `folder` only if its current hash matches `hash`.
    /// Blocks while re-hashing the folder, so never call on the main thread.
    public func approvePlugin(folder: URL, hash: String) throws(FlashError) {
        try approvePlugin(folderPath: Self.normalizedFolderPath(folder), hash: hash)
    }

    private static func normalizedFolderPath(_ folder: URL) -> String {
        var path = folder.path(percentEncoded: false)
        while path.count > 1 && path.hasSuffix("/") {
            path.removeLast()
        }
        return path
    }

    /// Path-string overload of `approvePlugin`.
    public func approvePlugin(folderPath: String, hash: String) throws(FlashError) {
        try twoStrings(folderPath, hash) { flash_plugin_approve(handle, $0, $1, $2, $3, $4) }
    }

    /// Clones `url` (`https://` only) into a staging folder and returns its absolute path, or `""`
    /// when the already-installed git plugin is already at the remote's current commit.
    /// Blocks on network I/O, so never call on the main thread.
    public func gitFetchPlugin(url: String) throws(FlashError) -> String {
        var url = url
        var folder = FlashStr(ptr: nil, len: 0)
        try url.withTypedUTF8 { (bytes) throws(FlashError) in
            try check { flash_plugin_git_fetch(handle, bytes.baseAddress, bytes.count, &folder, $0) }
        }
        defer { flash_string_free(folder) }
        return string(folder)
    }

    /// Declared settings of installed plugin `id` in manifest order. Secret values are never returned.
    public func pluginSettings(_ id: String) throws(FlashError) -> [PluginSetting] {
        var id = id
        var block: UnsafeMutablePointer<FlashListHeader>?
        try id.withTypedUTF8 { (bytes) throws(FlashError) in
            try check { flash_plugin_settings(handle, bytes.baseAddress, bytes.count, &block, $0) }
        }
        return try ListBlock.read(
            block, kind: FLASH_LIST_KIND_PLUGIN_SETTINGS.rawValue,
            minimumRecordSize: MemoryLayout<FlashPluginSettingRecord>.size
        ) { (list) throws(FlashError) in
            var out: [PluginSetting] = []
            out.reserveCapacity(list.count)
            for index in 0..<list.count {
                let raw = list.record(index, as: FlashPluginSettingRecord.self)
                guard let kind = PluginSettingKind(rawValue: raw.kind) else { continue }
                let choicesRaw = try list.text(raw.choices)
                let choices =
                    choicesRaw.isEmpty
                    ? [] : choicesRaw.split(separator: "\n", omittingEmptySubsequences: false).map(String.init)
                out.append(
                    PluginSetting(
                        kind: kind,
                        isRequired: raw.flags & UInt32(FLASH_PLUGIN_SETTING_FLAG_REQUIRED) != 0,
                        isStored: raw.flags & UInt32(FLASH_PLUGIN_SETTING_FLAG_STORED) != 0,
                        isMissing: raw.flags & UInt32(FLASH_PLUGIN_SETTING_FLAG_MISSING) != 0,
                        isStoredInvalid: raw.flags & UInt32(FLASH_PLUGIN_SETTING_FLAG_STORED_INVALID) != 0,
                        isSecretProvided: raw.flags & UInt32(FLASH_PLUGIN_SETTING_FLAG_SECRET_PROVIDED) != 0,
                        key: try list.text(raw.key),
                        title: try list.text(raw.title),
                        description: try list.text(raw.description),
                        placeholder: try list.text(raw.placeholder),
                        value: try list.text(raw.value),
                        defaultValue: try list.text(raw.default_value),
                        choices: choices))
            }
            return out
        }
    }

    /// Writes a non-secret plugin setting (`value` is a TOML fragment, or `""` to reset to default).
    public func setPluginSetting(_ id: String, key: String, value: String) throws(FlashError) {
        var id = id
        var key = key
        var value = value
        try id.withTypedUTF8 { (idBytes) throws(FlashError) in
            try key.withTypedUTF8 { (keyBytes) throws(FlashError) in
                try value.withTypedUTF8 { (valBytes) throws(FlashError) in
                    try check {
                        flash_plugin_setting_set(
                            handle,
                            idBytes.baseAddress, idBytes.count,
                            keyBytes.baseAddress, keyBytes.count,
                            valBytes.baseAddress, valBytes.count,
                            $0)
                    }
                }
            }
        }
    }

    /// Hands a secret setting's plaintext value (or `""` if absent/cleared) to the core in RAM only.
    public func providePluginSecret(_ id: String, key: String, value: String) throws(FlashError) {
        var id = id
        var key = key
        var value = value
        try id.withTypedUTF8 { (idBytes) throws(FlashError) in
            try key.withTypedUTF8 { (keyBytes) throws(FlashError) in
                try value.withTypedUTF8 { (valBytes) throws(FlashError) in
                    try check {
                        flash_plugin_secret_provide(
                            handle,
                            idBytes.baseAddress, idBytes.count,
                            keyBytes.baseAddress, keyBytes.count,
                            valBytes.baseAddress, valBytes.count,
                            $0)
                    }
                }
            }
        }
    }

    /// Root entries exposed by installed plugin or script folder `id` (for hotkey / alias editing).
    public func pluginEntries(_ id: String) throws(FlashError) -> [PluginEntry] {
        var id = id
        var block: UnsafeMutablePointer<FlashListHeader>?
        try id.withTypedUTF8 { (bytes) throws(FlashError) in
            try check { flash_plugin_entries(handle, bytes.baseAddress, bytes.count, &block, $0) }
        }
        return try ListBlock.read(
            block, kind: FLASH_LIST_KIND_PLUGIN_ENTRIES.rawValue,
            minimumRecordSize: MemoryLayout<FlashPluginEntryRecord>.size
        ) { (list) throws(FlashError) in
            var out: [PluginEntry] = []
            out.reserveCapacity(list.count)
            for index in 0..<list.count {
                let raw = list.record(index, as: FlashPluginEntryRecord.self)
                out.append(
                    PluginEntry(
                        itemKey: try list.text(raw.item_key),
                        title: try list.text(raw.title),
                        keyword: try list.text(raw.keyword),
                        subtitle: try list.text(raw.subtitle)))
            }
            return out
        }
    }
}
